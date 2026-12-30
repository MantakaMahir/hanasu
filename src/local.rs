//! On-device transcription with open-source models: Handy's catalog, and the much
//! smaller tinyasr models in `tiny.rs`.
//!
//! Models are downloaded on request into the shared Hugging Face cache, the same
//! place Handy keeps them, so a model either app downloaded is found by both.

use crate::tiny;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, TryLockError};
use std::time::Duration;
use transcribe_cpp::{CancelToken, Feature, Model, RunOptions, Session};

/// The rate-limit key and destination label for on-device transcription.
pub const DESTINATION: &str = "on-device";
pub const CHOOSE_MODEL: &str = "Choose an on-device model in Setup.";
pub const DOWNLOAD_MODEL: &str = "Download the selected on-device model in Setup.";
const FOLDER_ERROR: &str = "Hanasu couldn't create the folder for downloaded models.";
const NETWORK_ERROR: &str =
    "Couldn't download the model. Check your internet connection and try again.";
const VERIFY_ERROR: &str = "The downloaded model didn't match its published checksum. Try again.";
const CANCELLED: &str = "Model download cancelled.";
const CATALOG: &str = include_str!("../assets/models.json");

/// The library that runs a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    #[default]
    Transcribe,
    Tinyasr,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct CatalogModel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub repository: String,
    pub revision: String,
    pub license: String,
    pub parameters: String,
    pub languages: Vec<String>,
    pub recommended: bool,
    pub filename: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub engine: Engine,
}

impl CatalogModel {
    /// Files the model needs that other models use too.
    fn shared(&self) -> &'static [CatalogModel] {
        match self.engine {
            Engine::Transcribe => &[],
            Engine::Tinyasr => tiny::shared(),
        }
    }

    /// The whole download, in bytes.
    pub fn download_size(&self) -> u64 {
        self.size + self.shared().iter().map(|file| file.size).sum::<u64>()
    }
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<CatalogModel>,
}

pub fn catalog() -> &'static [CatalogModel] {
    static MODELS: OnceLock<Vec<CatalogModel>> = OnceLock::new();
    MODELS.get_or_init(|| {
        serde_json::from_str::<Catalog>(CATALOG)
            .map(|catalog| catalog.models)
            .unwrap_or_default()
    })
}

pub fn find(id: &str) -> Option<&'static CatalogModel> {
    catalog().iter().find(|model| model.id == id)
}

/// The Hugging Face hub cache, following the same variables as the `hf` tools.
fn hub_dir() -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let home = if cfg!(windows) {
        var("USERPROFILE")
    } else {
        var("HOME")
    };
    var("HF_HUB_CACHE")
        .or_else(|| var("HF_HOME").map(|path| path.join("hub")))
        .or_else(|| home.map(|path| path.join(".cache").join("huggingface").join("hub")))
}

pub fn model_path(model: &CatalogModel) -> Option<PathBuf> {
    Some(
        hub_dir()?
            .join(format!("models--{}", model.repository.replace('/', "--")))
            .join("snapshots")
            .join(&model.revision)
            .join(&model.filename),
    )
}

pub fn installed(model: &CatalogModel) -> bool {
    has_file(model) && model.shared().iter().all(has_file)
}

fn has_file(model: &CatalogModel) -> bool {
    model_path(model)
        .and_then(|path| fs::metadata(path).ok())
        .is_some_and(|metadata| metadata.is_file() && metadata.len() == model.size)
}

/// Downloads `model` and what it needs into the shared cache, verifying sizes and
/// SHA-256. `progress` receives the bytes ready so far, up to `download_size`.
pub fn download(
    model: &CatalogModel,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), &'static str> {
    let mut ready = 0;
    for file in model.shared().iter().chain([model]) {
        download_file(file, cancelled, &mut |received| progress(ready + received))?;
        ready += file.size;
        progress(ready);
    }
    Ok(())
}

fn download_file(
    model: &CatalogModel,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), &'static str> {
    if has_file(model) {
        return Ok(());
    }
    let path = model_path(model).ok_or(FOLDER_ERROR)?;
    let folder = path.parent().ok_or(FOLDER_ERROR)?;
    fs::create_dir_all(folder).map_err(|_| FOLDER_ERROR)?;
    let name = path.file_name().ok_or(FOLDER_ERROR)?.to_string_lossy();
    let partial = folder.join(format!("{name}.hanasu-part"));
    let result = fetch(model, &partial, cancelled, progress).and_then(|()| {
        let _ = fs::remove_file(&path);
        fs::rename(&partial, &path).map_err(|_| FOLDER_ERROR)
    });
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

fn fetch(
    model: &CatalogModel,
    partial: &std::path::Path,
    cancelled: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), &'static str> {
    let url = format!(
        "https://huggingface.co/{}/resolve/{}/{}",
        model.repository, model.revision, model.filename
    );
    let client = reqwest::blocking::Client::builder()
        .https_only(true)
        .user_agent(concat!("Hanasu/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        // Applies to each read, not the whole download, so a stalled connection ends.
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| NETWORK_ERROR)?;
    let mut response = client
        .get(url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|_| NETWORK_ERROR)?;
    let mut file = File::create(partial).map_err(|_| FOLDER_ERROR)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0_u8; 256 * 1024];
    let mut written = 0_u64;
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(CANCELLED);
        }
        let read = response.read(&mut buffer).map_err(|_| NETWORK_ERROR)?;
        if read == 0 {
            break;
        }
        written += read as u64;
        if written > model.size {
            return Err(VERIFY_ERROR);
        }
        hash.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|_| "Couldn't save the model. Check that your disk has enough free space.")?;
        progress(written);
    }
    file.sync_all().map_err(|_| FOLDER_ERROR)?;
    let mut digest = String::with_capacity(64);
    for byte in hash.finalize() {
        use std::fmt::Write;
        let _ = write!(digest, "{byte:02x}");
    }
    if written != model.size || digest != model.sha256 {
        return Err(VERIFY_ERROR);
    }
    Ok(())
}

/// Removes a downloaded model. When the cache entry is a link to a blob, the blob
/// goes too, so the space is actually freed.
pub fn delete(model: &CatalogModel) -> Result<(), &'static str> {
    {
        // A cancelled dictation can still be running; don't freeze the window on it.
        let mut cache = match LOADED.try_lock() {
            Ok(cache) => cache,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return Err("The on-device model is still working. Try again in a moment.");
            }
        };
        if cache.as_ref().is_some_and(|(id, _)| id == &model.id) {
            *cache = None;
        }
    }
    delete_file(model)?;
    // Another model may still need the shared files.
    let needed = catalog()
        .iter()
        .any(|other| other.engine == model.engine && has_file(other));
    if !needed {
        for file in model.shared() {
            delete_file(file)?;
        }
    }
    Ok(())
}

/// Removes a downloaded model's file without touching a loaded copy.
pub fn delete_file(model: &CatalogModel) -> Result<(), &'static str> {
    let error = "Couldn't delete the model file.";
    let Some(path) = model_path(model) else {
        return Ok(());
    };
    let target = fs::symlink_metadata(&path)
        .ok()
        .filter(|metadata| metadata.file_type().is_symlink())
        .and_then(|_| fs::canonicalize(&path).ok());
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(error),
    }
    if let Some(blob) = target.filter(|blob| {
        blob.parent()
            .and_then(|parent| parent.file_name())
            .is_some_and(|name| name == "blobs")
    }) {
        let _ = fs::remove_file(blob);
    }
    Ok(())
}

enum Loaded {
    Transcribe(Session),
    Tiny(Box<tiny::Recognizer>),
}

impl Loaded {
    fn open(model: &CatalogModel) -> Result<Self, &'static str> {
        if !installed(model) {
            return Err(DOWNLOAD_MODEL);
        }
        let path = |model| model_path(model).ok_or(DOWNLOAD_MODEL);
        match model.engine {
            Engine::Transcribe => Model::load(&path(model)?)
                .and_then(|loaded| loaded.session())
                .map(Self::Transcribe)
                .map_err(|_| {
                    "Couldn't load the on-device model. Delete it in Setup and download it again."
                }),
            Engine::Tinyasr => {
                let [vad, detector] = tiny::shared();
                tiny::Recognizer::load(&path(model)?, &path(vad)?, &path(detector)?)
                    .map(|recognizer| Self::Tiny(Box::new(recognizer)))
            }
        }
    }
}

/// The last used model stays loaded between dictations.
static LOADED: Mutex<Option<(String, Loaded)>> = Mutex::new(None);

fn loaded() -> std::sync::MutexGuard<'static, Option<(String, Loaded)>> {
    LOADED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Loads `model` while the user is still speaking, so the transcript comes sooner.
/// Failures are left for `transcribe` to report.
pub fn preload(model: &CatalogModel) {
    let _ = load(&mut loaded(), model);
}

fn load<'a>(
    cache: &'a mut Option<(String, Loaded)>,
    model: &CatalogModel,
) -> Result<&'a mut Loaded, &'static str> {
    if cache.as_ref().is_none_or(|(id, _)| id != &model.id) {
        // Free the old model first, so two never share the memory.
        *cache = None;
        *cache = Some((model.id.clone(), Loaded::open(model)?));
    }
    cache
        .as_mut()
        .map(|(_, loaded)| loaded)
        .ok_or(DOWNLOAD_MODEL)
}

fn run_options(
    session: &Session,
    model: &CatalogModel,
    vocabulary: &[String],
    languages: &[String],
) -> RunOptions {
    let mut options = RunOptions::default();
    if session.model().supports(Feature::Vocabulary) {
        options.vocabulary = vocabulary.to_vec();
    }
    if let [language] = languages
        && model.languages.len() > 1
        && model.languages.iter().any(|code| code == language)
    {
        options.language = Some(language.clone());
    }
    options
}

pub fn transcribe(
    model: &CatalogModel,
    wav: &[u8],
    vocabulary: &[String],
    languages: &[String],
) -> Result<Option<String>, &'static str> {
    let pcm = decode(wav)?;
    let mut cache = loaded();
    let text = match load(&mut cache, model)? {
        Loaded::Transcribe(session) => {
            let options = run_options(session, model, vocabulary, languages);
            session
                .run(&pcm, &options)
                .map_err(|_| "The on-device model couldn't transcribe this recording.")?
                .text
        }
        Loaded::Tiny(recognizer) => recognizer
            .transcribe(&pcm, vocabulary, languages, &|| false)?
            .unwrap_or_default(),
    };
    let text = text.trim();
    Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// Transcribes the audio so far for the live preview. `cancel` stops it early,
/// so the final transcript never waits long for a preview.
pub fn preview(
    model: &CatalogModel,
    wav: &[u8],
    vocabulary: &[String],
    languages: &[String],
    cancel: &CancelToken,
) -> Option<String> {
    let pcm = decode(wav).ok()?;
    let mut cache = loaded();
    if cancel.is_cancelled() {
        return None;
    }
    let text = match load(&mut cache, model).ok()? {
        Loaded::Transcribe(session) => {
            // A preview that can't be stopped could hold up the final transcript.
            if !session.model().supports(Feature::Cancellation) {
                return None;
            }
            let options = run_options(session, model, vocabulary, languages);
            session.set_cancel_token(cancel);
            let transcript = session.run(&pcm, &options);
            session.clear_cancel_token();
            transcript.ok()?.text
        }
        Loaded::Tiny(recognizer) => recognizer
            .transcribe(&pcm, vocabulary, languages, &|| cancel.is_cancelled())
            .ok()??,
    };
    let text = text.trim();
    (!text.is_empty() && !cancel.is_cancelled()).then(|| text.to_owned())
}

/// Hanasu's WAV clips are 16 kHz mono; the engine wants f32 samples in [-1, 1].
fn decode(wav: &[u8]) -> Result<Vec<f32>, &'static str> {
    let error = "Couldn't read the recorded audio.";
    let mut reader = hound::WavReader::new(Cursor::new(wav)).map_err(|_| error)?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.sample_rate != 16_000 {
        return Err(error);
    }
    match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| error),
        hound::SampleFormat::Int => {
            let scale = (1_i64 << (spec.bits_per_sample - 1)) as f32;
            reader
                .samples::<i32>()
                .map(|sample| sample.map(|value| value as f32 / scale))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_complete_and_safe_to_build_paths_from() {
        let models = catalog();
        assert!(models.len() > 20);
        assert!(models.iter().any(|model| model.recommended));
        for model in models {
            assert_eq!(model.sha256.len(), 64);
            assert_eq!(model.revision.len(), 40);
            assert!(model.size > 0);
            let extension = match model.engine {
                Engine::Transcribe => ".gguf",
                Engine::Tinyasr => ".tzf.gz",
            };
            assert!(model.filename.ends_with(extension));
            assert!(!model.filename.contains("..") && !model.filename.contains('\\'));
            assert!(!model.filename.starts_with('/'));
            assert!(!model.repository.contains("..") && model.repository.matches('/').count() == 1);
        }
    }

    #[test]
    fn model_paths_follow_the_hugging_face_cache_layout() {
        let model = find("parakeet-unified-en-0.6b").unwrap();
        let path = model_path(model).unwrap();
        let text = path.to_string_lossy().replace('\\', "/");
        assert!(text.ends_with(&format!(
            "models--handy-computer--parakeet-unified-en-0.6b-gguf/snapshots/{}/{}",
            model.revision, model.filename
        )));
    }

    /// Downloads real models, so CI runs these on their own with `-- --ignored`.
    #[test]
    #[ignore = "downloads about 80 MB"]
    fn downloads_transcribes_and_deletes_real_models() {
        check_real_models(
            &["moonshine-tiny", "whisper-tiny"],
            &[(0, "what your country can do for you")],
        );
    }

    #[test]
    #[ignore = "downloads about 40 MB"]
    fn downloads_transcribes_and_deletes_a_tinyasr_model() {
        // tinyasr alone doesn't notice the last word when the recording starts right on it.
        check_real_models(
            &["tinyasr-en-ru-uk"],
            &[
                (0, "what your country can do for you"),
                (161_333, "country"),
            ],
        );
    }

    /// `expected`: a sample of the clip to start from, and words that must be heard.
    fn check_real_models(ids: &[&str], expected: &[(usize, &str)]) {
        // A model can't be deleted while another test is transcribing.
        static TURN: Mutex<()> = Mutex::new(());
        let _turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let speech = decode(include_bytes!("../tests/fixtures/jfk.wav")).unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let wav_from = |start: usize| {
            let mut wav = Cursor::new(Vec::new());
            let mut writer = hound::WavWriter::new(&mut wav, spec).unwrap();
            for sample in &speech[start..] {
                writer
                    .write_sample((sample * f32::from(i16::MAX)) as i16)
                    .unwrap();
            }
            writer.finalize().unwrap();
            wav.into_inner()
        };
        let vocabulary = ["Americans".to_owned()];
        for id in ids {
            let model = find(id).unwrap();
            let already_installed = installed(model);
            let mut received = 0;
            download(model, &AtomicBool::new(false), &mut |bytes| {
                received = bytes
            })
            .unwrap();
            assert!(installed(model));
            assert!(already_installed || received == model.download_size());

            for (start, words) in expected {
                let wav = wav_from(*start);
                let text = transcribe(model, &wav, &vocabulary, &["en".to_owned()])
                    .unwrap()
                    .unwrap_or_default()
                    .to_lowercase();
                assert!(text.contains(words), "{id} from {start}: {text}");
            }

            if !already_installed {
                delete(model).unwrap();
                assert!(!installed(model));
            }
        }
    }
}
