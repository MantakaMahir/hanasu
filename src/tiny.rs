//! tinyasr: small models that know one language or a few related ones, about 35 MB each,
//! run by the library in `vendor/tinyasr`.
//!
//! The model list shows them as one model. It hears which language is spoken and writes
//! with the part that knows it, which is downloaded the first time it is needed.

use crate::library;
use crate::local::{self, CatalogModel, Engine};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;
use tinyasr::lid;

/// The model's id in the catalog. Its own file is the one that tells languages apart.
pub const ID: &str = "tinyasr";
const REPOSITORY: &str = "TelegramMessenger/TinyASR";
const REVISION: &str = "0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239";
const PARTS: &str = include_str!("../assets/tinyasr.json");
const SAMPLE_RATE: usize = 16_000;
/// More threads than this barely make a transcript faster.
const MAX_THREADS: usize = 4;
/// Parts kept in memory, for people who switch between two languages.
const MAX_LOADED: usize = 2;
/// Silence put before the audio, in samples. Without it, speech that starts right away
/// can go unnoticed.
const LEAD: usize = 8_000;
/// The least audio worth reading, in samples.
const SHORTEST: usize = 3_200;
/// How much louder quiet speech may be made.
const MAX_GAIN: f32 = 30.0;
const LOAD_ERROR: &str =
    "Couldn't load the on-device model. Delete it in Setup and download it again.";

/// Files every language needs: one finds speech, one splits long text into paragraphs.
pub fn shared() -> &'static [CatalogModel; 2] {
    static SHARED: OnceLock<[CatalogModel; 2]> = OnceLock::new();
    SHARED.get_or_init(|| {
        let file = |id: &str, filename: &str, license: &str, size, sha256: &str| CatalogModel {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            repository: REPOSITORY.into(),
            revision: REVISION.into(),
            license: license.into(),
            parameters: String::new(),
            languages: Vec::new(),
            recommended: false,
            filename: filename.into(),
            size,
            sha256: sha256.into(),
            engine: Engine::Tinyasr,
        };
        [
            file(
                "silero-vad",
                "models/silero_vad.onnx.gz",
                "mit",
                1_936_861,
                "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
            ),
            file(
                "tinypar",
                "models/tinypar.tpar.gz",
                "apache-2.0",
                714_826,
                "cc84c450dd4e4fd84932e09f1e4154cced22ce2026a2e949d26ceeca072a4d50",
            ),
        ]
    })
}

/// The models for one language or a few related ones.
pub fn parts() -> &'static [CatalogModel] {
    static MODELS: OnceLock<Vec<CatalogModel>> = OnceLock::new();
    MODELS.get_or_init(|| local::parse_catalog(PARTS))
}

/// The parts to download for the `chosen` languages, or for the one to expect when none
/// are chosen.
pub fn needed(chosen: &[String]) -> Vec<&'static CatalogModel> {
    let mut needed: Vec<&CatalogModel> = Vec::new();
    for part in chosen.iter().filter_map(|language| part(language, chosen)) {
        if !needed.iter().any(|other| other.id == part.id) {
            needed.push(part);
        }
    }
    if needed.is_empty() {
        needed.extend(part(&Spoken::load().language, &[]));
    }
    needed
}

/// The part to write `language` with. One that knows all of the `chosen` languages comes
/// first, then a downloaded one.
fn part(language: &str, chosen: &[String]) -> Option<&'static CatalogModel> {
    let able = || parts().iter().filter(|part| knows(part, language));
    able()
        .find(|part| chosen.len() > 1 && chosen.iter().all(|language| knows(part, language)))
        .or_else(|| able().find(|part| local::has_file(part)))
        .or_else(|| able().next())
}

fn knows(part: &CatalogModel, language: &str) -> bool {
    part.languages.iter().any(|known| known == base(language))
}

/// The language of a code that also names a variant, such as `ku` for `ku-Sorani`.
fn base(code: &str) -> &str {
    code.split('-').next().unwrap_or(code)
}

/// The language to expect until another one is heard. It is kept between runs, because
/// a word or two is not enough to tell languages apart.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
struct Spoken {
    language: String,
    /// Heard in a dictation, not only assumed from the computer's language.
    heard: bool,
}

impl Spoken {
    fn file() -> Option<PathBuf> {
        // Tests must not change what the installed app expects.
        (!cfg!(test)).then_some(())?;
        Some(library::data_dir().ok()?.join("spoken-language.json"))
    }

    fn load() -> Self {
        Self::file()
            .and_then(|path| fs::read(path).ok())
            .and_then(|json| serde_json::from_slice::<Self>(&json).ok())
            .filter(|spoken| part(&spoken.language, &[]).is_some())
            .unwrap_or_else(|| Self {
                language: parts()
                    .iter()
                    .find(|part| local::has_file(part))
                    .and_then(|part| part.languages.first().cloned())
                    .unwrap_or_else(|| "en".into()),
                heard: false,
            })
    }

    fn save(&self) {
        if let (Some(path), Ok(json)) = (Self::file(), serde_json::to_vec(self)) {
            let _ = path.parent().map(fs::create_dir_all);
            let _ = fs::write(path, json);
        }
    }

    /// Whether speech is in another language than this one. `other` is how likely the
    /// likeliest language is, and `this` how likely the expected one is.
    ///
    /// Measured on 272 recordings in 68 languages: this moves away from the right language
    /// in 2 of them, and notices a new one in 3 of 4 full sentences.
    fn moves(&self, other: f32, this: f32) -> bool {
        if self.heard {
            other >= 0.75 || (other >= 0.6 && this <= 0.05)
        } else {
            other >= 0.4
        }
    }
}

type Notify = Box<dyn Fn(String) + Send + Sync>;
static ON_DOWNLOAD: OnceLock<Notify> = OnceLock::new();

/// Calls `notify` with the language whenever a dictation has to wait for its download.
pub fn on_download(notify: impl Fn(String) + Send + Sync + 'static) {
    let _ = ON_DOWNLOAD.set(Box::new(notify));
}

/// Expect `language` in the next dictation, if a part knows it.
pub fn expect(language: &str) {
    if part(language, &[]).is_some() {
        Spoken {
            language: language.into(),
            heard: false,
        }
        .save();
    }
}

pub struct Recognizer {
    vad: Vec<u8>,
    /// Missing until the next download for a model from Hanasu 0.8.0.
    paragraphs: Option<Vec<u8>>,
    /// Tells languages apart.
    detector: lid::Model,
    threads: usize,
    /// The parts in use, the latest one last.
    loaded: Vec<(&'static str, tinyasr::Models)>,
    spoken: Spoken,
}

impl Recognizer {
    pub fn load(detector: &Path) -> Result<Self, &'static str> {
        let [vad, paragraphs] = shared();
        let vad = read(vad)?;
        let threads = std::thread::available_parallelism()
            .map_or(1, |threads| threads.get())
            .min(MAX_THREADS);
        let mut detector = lid::Model::from_bytes(&unzip(detector)?).map_err(|_| LOAD_ERROR)?;
        detector.set_vad(&vad).map_err(|_| LOAD_ERROR)?;
        detector.set_threads(threads);
        let mut recognizer = Self {
            vad,
            paragraphs: read(paragraphs).ok(),
            detector,
            threads,
            loaded: Vec::new(),
            spoken: Spoken::load(),
        };
        // Ready before the recording ends.
        if let Some(part) = part(&recognizer.spoken.language, &[]).filter(|p| local::has_file(p)) {
            recognizer.open(part)?;
        }
        Ok(recognizer)
    }

    /// Makes `part` the last loaded one.
    fn open(&mut self, part: &'static CatalogModel) -> Result<(), &'static str> {
        if let Some(index) = self.loaded.iter().position(|(id, _)| *id == part.id) {
            let part = self.loaded.remove(index);
            self.loaded.push(part);
            return Ok(());
        }
        let mut models = tinyasr::Models::load(tinyasr::Files {
            asr: &read(part)?,
            vad: &self.vad,
        })
        .map_err(|_| LOAD_ERROR)?;
        models.set_threads(self.threads);
        models
            .set_para(self.paragraphs.as_deref())
            .map_err(|_| LOAD_ERROR)?;
        if self.loaded.len() == MAX_LOADED {
            self.loaded.remove(0);
        }
        self.loaded.push((part.id.as_str(), models));
        Ok(())
    }

    /// The text in 16 kHz mono audio, or None once `cancelled` says to stop.
    ///
    /// A `preview` neither downloads a language nor changes which one to expect.
    ///
    /// tinyasr skips speech that is much softer than what came before it, so whatever is
    /// left after the last words is read again on its own, until nothing more is heard.
    pub fn transcribe(
        &mut self,
        pcm: &[f32],
        vocabulary: &[String],
        chosen: &[String],
        preview: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<String>, &'static str> {
        let language = self.language(pcm, chosen, preview);
        let part = part(&language, chosen).ok_or(LOAD_ERROR)?;
        if !local::has_file(part) {
            if preview {
                return Ok(None);
            }
            if let Some(notify) = ON_DOWNLOAD.get() {
                notify(base(&language).into());
            }
            local::download_file(part, &AtomicBool::new(false), &mut |_| {})?;
        }
        self.open(part)?;
        let (_, models) = self.loaded.last().ok_or(LOAD_ERROR)?;
        let phrases = vocabulary.iter().map(String::as_str).collect::<Vec<_>>();
        let mut text = String::new();
        let mut rest = pcm;
        let mut most = MAX_GAIN;
        while rest.len() >= SHORTEST {
            let gain = gain(rest, most);
            let mut pieces = tinyasr::Transcription::new(models, &language, tinyasr::DEFAULT_BEAM)
                .map_err(|_| "The on-device model couldn't transcribe this recording.")?;
            pieces.set_context_phrases(&phrases, tinyasr::DEFAULT_CONTEXT_SCORE);
            pieces.push(&[0.0; LEAD]);
            for chunk in rest.chunks(SAMPLE_RATE) {
                pieces.push(&louder(chunk, gain));
            }
            pieces.finish();
            let mut heard = 0;
            while let Some(words) = pieces.next() {
                heard = (pieces.position() * SAMPLE_RATE as f32) as usize;
                for word in words {
                    if !word.join && !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(&word.text);
                }
                if cancelled() {
                    return Ok(None);
                }
            }
            if heard <= LEAD {
                break;
            }
            rest = &rest[(heard - LEAD).min(rest.len())..];
            // Background noise shouldn't be made as loud as speech.
            most = (gain * 8.0).min(MAX_GAIN);
        }
        // tinyasr adds a full stop when it doesn't see one, also after "।".
        Ok(Some(text.replace("।.", "।")))
    }

    /// The one language to transcribe in: the only `chosen` one, or the one heard. When
    /// languages are chosen, it is always one of them.
    fn language(&mut self, pcm: &[f32], chosen: &[String], preview: bool) -> String {
        let known = self.detector.languages();
        let candidates = chosen
            .iter()
            .map(String::as_str)
            .filter(|language| part(language, &[]).is_some())
            .collect::<Vec<_>>();
        if let [only] = candidates[..]
            // Kurdish is two languages under one code.
            && known.iter().filter(|code| base(code) == only).count() < 2
        {
            return only.into();
        }
        let expected = self.spoken.language.clone();
        let start = &pcm[..pcm.len().min(60 * SAMPLE_RATE)];
        let start = louder(start, gain(start, MAX_GAIN));
        if !candidates.is_empty() {
            return match self.detector.detect(&start, &candidates) {
                Some((language, _)) => language,
                None if candidates.contains(&base(&expected)) => expected,
                None => candidates[0].into(),
            };
        }
        let speech = self.detector.speech(&start).unwrap_or(start);
        if speech.is_empty() {
            return expected;
        }
        let likely = self.detector.predict_parallel(&speech, lid::Mode::Fast);
        let this = known
            .iter()
            .zip(&likely)
            .filter(|(code, _)| base(code) == base(&expected))
            .map(|(_, likely)| likely)
            .sum::<f32>();
        let Some((language, other)) = known
            .iter()
            .zip(&likely)
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(language, likely)| (language.clone(), *likely))
            .filter(|(language, _)| part(language, &[]).is_some())
        else {
            return expected;
        };
        if language != expected && !self.spoken.moves(other, this) {
            return expected;
        }
        // A guess is good for one dictation, but it isn't what to expect in the next one.
        if other >= 0.6 && !preview {
            let spoken = Spoken {
                language: language.clone(),
                heard: true,
            };
            if spoken != self.spoken {
                spoken.save();
                self.spoken = spoken;
            }
        }
        language
    }
}

/// How much louder to make the audio, up to `most` times, so that a quiet microphone
/// reaches the level the models expect.
fn gain(pcm: &[f32], most: f32) -> f32 {
    let mut levels = pcm
        .chunks(SAMPLE_RATE / 50)
        .map(|frame| (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt())
        .collect::<Vec<_>>();
    levels.sort_by(f32::total_cmp);
    let speech = levels.get(levels.len() * 9 / 10).copied().unwrap_or(0.0);
    let peak = pcm.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    (0.1 / speech.max(1e-6))
        .min(0.95 / peak.max(1e-6))
        .clamp(1.0, most)
}

fn louder(pcm: &[f32], gain: f32) -> Vec<f32> {
    pcm.iter().map(|sample| sample * gain).collect()
}

fn read(file: &CatalogModel) -> Result<Vec<u8>, &'static str> {
    unzip(&local::model_path(file).ok_or(LOAD_ERROR)?)
}

fn unzip(path: &Path) -> Result<Vec<u8>, &'static str> {
    let file = File::open(path).map_err(|_| LOAD_ERROR)?;
    let mut bytes = Vec::new();
    GzDecoder::new(BufReader::new(file))
        .read_to_end(&mut bytes)
        .map_err(|_| LOAD_ERROR)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_quiet_audio_is_made_louder() {
        let tone = |level: f32| {
            (0..SAMPLE_RATE)
                .map(|i| level * (i as f32 * 0.2).sin())
                .collect::<Vec<_>>()
        };
        assert_eq!(gain(&tone(0.5), MAX_GAIN), 1.0);
        let quiet = tone(0.01);
        let raised = gain(&quiet, MAX_GAIN);
        assert!((10.0..20.0).contains(&raised), "{raised}");
        assert_eq!(gain(&quiet, 4.0), 4.0);
        assert_eq!(gain(&[0.0; 400], MAX_GAIN), MAX_GAIN);
        // One loud click must not be pushed past full scale.
        let mut click = quiet.clone();
        click[0] = 0.9;
        assert!(gain(&click, MAX_GAIN) * 0.9 <= 0.96);
        assert_eq!(gain(&[], MAX_GAIN), MAX_GAIN);
    }

    #[test]
    fn every_language_has_a_part() {
        let model = local::find(ID).unwrap();
        assert_eq!(model.languages.len(), 73);
        for language in &model.languages {
            assert!(part(language, &[]).is_some(), "{language}");
        }
        assert!(part("cy", &[]).is_none());
        assert!(knows(part("ku-Sorani", &[]).unwrap(), "ku"));
        for part in parts() {
            assert!(part.filename.ends_with(".tzf.gz"));
            assert_eq!(part.sha256.len(), 64);
            assert_eq!(part.revision, REVISION);
            assert!(
                part.languages
                    .iter()
                    .all(|code| model.languages.contains(code))
            );
        }
    }

    #[test]
    fn chosen_languages_share_a_part_when_one_knows_them_all() {
        let needed = |codes: &[&str]| {
            let chosen = codes
                .iter()
                .map(|code| (*code).to_owned())
                .collect::<Vec<_>>();
            super::needed(&chosen)
                .iter()
                .map(|part| part.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(needed(&["en", "es"]), ["tinyasr-en-es-it-pt"]);
        assert_eq!(needed(&["en", "bn"]).len(), 2);
        // A language no part knows changes nothing.
        assert_eq!(needed(&["cy"]), needed(&[]));
        assert_eq!(needed(&[]).len(), 1);
    }

    #[test]
    fn one_unsure_guess_does_not_change_the_language() {
        let spoken = |heard| Spoken {
            language: "en".into(),
            heard,
        };
        assert!(spoken(true).moves(0.8, 0.1));
        assert!(spoken(true).moves(0.65, 0.01));
        assert!(!spoken(true).moves(0.65, 0.2));
        assert!(!spoken(true).moves(0.5, 0.0));
        assert!(spoken(false).moves(0.5, 0.3));
        assert!(!spoken(false).moves(0.3, 0.2));
    }
}
