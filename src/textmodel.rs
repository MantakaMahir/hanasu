//! On-device text models for cleanup and other text instructions.
//!
//! The models are Qwen3 GGUF files, downloaded on request into the shared Hugging Face
//! cache like the speech models in `local.rs`. They run with candle, a pure-Rust engine,
//! on the CPU, or on the GPU through Metal on a Mac.

mod bpe;

use crate::local::{self, CatalogModel};
use bpe::Bpe;
use candle_core::quantized::gguf_file;
use candle_core::{Device, Tensor};
use candle_transformers::models::quantized_qwen3::ModelWeights;
use serde::Deserialize;
use std::fs::File;
use std::io::BufReader;
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};

pub const DOWNLOAD_MODEL: &str = "Download the selected on-device text model in Styles.";
pub const UNSUPPORTED: &str =
    "On-device text models need an ARM processor with half-precision math (ARMv8.2 or newer).";
const LOAD_ERROR: &str =
    "Couldn't load the on-device text model. Delete it in Styles and download it again.";
const RUN_ERROR: &str = "The on-device text model couldn't process this text.";
const CATALOG: &str = include_str!("../assets/text-models.json");
/// Prompt and answer together stay within this many tokens, which keeps memory and
/// time predictable. Dictations are far shorter.
const CONTEXT: usize = 4096;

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

/// The model that suits a computer with `memory` bytes of RAM. Running a model takes
/// about twice its download size, and the larger ones are slow without a fast CPU.
pub fn recommended(memory: Option<u64>) -> &'static str {
    const GB: u64 = 1 << 30;
    match memory {
        Some(memory) if memory >= 16 * GB => "qwen3-4b",
        Some(memory) if memory >= 8 * GB => "qwen3-1.7b",
        _ => "qwen3-0.6b",
    }
}

/// Whether this processor can run the text models. On Linux ARM64 the engine is built
/// for ARMv8.2 half-precision math, which older boards such as the Raspberry Pi 4 lack.
pub fn supported() -> bool {
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        let capabilities = unsafe { libc::getauxval(libc::AT_HWCAP) };
        let needed = libc::HWCAP_FPHP | libc::HWCAP_ASIMDHP;
        capabilities & needed == needed
    }
    #[cfg(not(all(target_os = "linux", target_arch = "aarch64")))]
    {
        true
    }
}

/// The recommendation for this computer, worked out once.
pub fn recommended_here() -> &'static str {
    static ID: OnceLock<&'static str> = OnceLock::new();
    ID.get_or_init(|| recommended(total_memory()))
}

/// Total physical memory, if the system reports it.
pub fn total_memory() -> Option<u64> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullTotalPhys)
    }
    #[cfg(target_os = "linux")]
    {
        let info = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = info.lines().find(|line| line.starts_with("MemTotal:"))?;
        let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kib * 1024)
    }
    #[cfg(target_os = "macos")]
    {
        let mut memory = 0_u64;
        let mut size = size_of::<u64>();
        let found = unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&raw mut memory).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        found.then_some(memory)
    }
}

struct Engine {
    id: String,
    weights: ModelWeights,
    bpe: Bpe,
    device: Device,
    start: u32,
    end: u32,
    stops: [u32; 2],
    think: [u32; 2],
}

/// The last used model stays loaded between dictations.
static LOADED: Mutex<Option<Engine>> = Mutex::new(None);

fn loaded() -> MutexGuard<'static, Option<Engine>> {
    LOADED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Loads `model` while the user is still speaking. Failures are left for `generate`.
pub fn preload(model: &CatalogModel) {
    let mut cache = loaded();
    let _ = load(&mut cache, model, false);
}

/// Unloads `model` if it is loaded, then removes its file.
pub fn delete(model: &CatalogModel) -> Result<(), &'static str> {
    {
        let mut cache = match LOADED.try_lock() {
            Ok(cache) => cache,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return Err("The on-device text model is still working. Try again in a moment.");
            }
        };
        if cache.as_ref().is_some_and(|engine| engine.id == model.id) {
            *cache = None;
        }
    }
    local::delete_file(model)
}

fn load(
    cache: &mut Option<Engine>,
    model: &CatalogModel,
    cpu_only: bool,
) -> Result<(), &'static str> {
    if cache
        .as_ref()
        .is_some_and(|engine| engine.id == model.id && (!cpu_only || engine.device.is_cpu()))
    {
        return Ok(());
    }
    *cache = None;
    if !supported() {
        return Err(UNSUPPORTED);
    }
    let path = local::model_path(model)
        .filter(|_| local::installed(model))
        .ok_or(DOWNLOAD_MODEL)?;
    let mut devices = Vec::new();
    #[cfg(target_os = "macos")]
    if !cpu_only && let Ok(metal) = Device::new_metal(0) {
        devices.push(metal);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cpu_only;
    devices.push(Device::Cpu);
    for device in devices {
        let mut file = BufReader::new(File::open(&path).map_err(|_| LOAD_ERROR)?);
        let content = gguf_file::Content::read(&mut file).map_err(|_| LOAD_ERROR)?;
        let bpe = Bpe::from_gguf(&content.metadata).ok_or(LOAD_ERROR)?;
        let token = |text: &str| bpe.id(text).ok_or(LOAD_ERROR);
        let (start, end, eot) = (
            token("<|im_start|>")?,
            token("<|im_end|>")?,
            token("<|endoftext|>")?,
        );
        let think = [token("<think>")?, token("</think>")?];
        let Ok(weights) = ModelWeights::from_gguf(content, &mut file, &device) else {
            continue;
        };
        *cache = Some(Engine {
            id: model.id.clone(),
            weights,
            bpe,
            device,
            start,
            end,
            stops: [end, eot],
            think,
        });
        return Ok(());
    }
    Err(LOAD_ERROR)
}

/// Runs `system` instructions over `input` and returns the model's answer. Gives up
/// with an error when the answer doesn't finish within `limit`, or would run longer
/// than about 1,000 tokens or twice the input, whichever is more.
pub fn generate(
    model: &CatalogModel,
    system: &str,
    input: &str,
    limit: Duration,
) -> Result<String, &'static str> {
    let deadline = Instant::now() + limit;
    let mut cache = loaded();
    load(&mut cache, model, false)?;
    let engine = cache.as_mut().ok_or(DOWNLOAD_MODEL)?;
    match engine.run(system, input, deadline) {
        Err(Failure::Engine) if !engine.device.is_cpu() => {
            // The GPU path failed; the CPU is slower but dependable.
            load(&mut cache, model, true)?;
            let engine = cache.as_mut().ok_or(DOWNLOAD_MODEL)?;
            engine
                .run(system, input, deadline)
                .map_err(Failure::message)
        }
        result => result.map_err(Failure::message),
    }
}

enum Failure {
    Engine,
    Message(&'static str),
}

impl Failure {
    fn message(self) -> &'static str {
        match self {
            Self::Engine => RUN_ERROR,
            Self::Message(message) => message,
        }
    }
}

impl From<candle_core::Error> for Failure {
    fn from(_: candle_core::Error) -> Self {
        Self::Engine
    }
}

impl Engine {
    /// Qwen3's chat template with thinking turned off. Examples in the instructions
    /// become earlier turns, which small models follow far better.
    fn prompt(&self, system: &str, input: &str) -> (Vec<u32>, usize) {
        let (system, examples) = split_examples(system);
        let mut ids = Vec::new();
        self.turn(&mut ids, "system", &system);
        for (example, answer) in &examples {
            self.turn(&mut ids, "user", example);
            self.answer(&mut ids);
            ids.extend(self.bpe.encode(answer));
            ids.push(self.end);
            ids.extend(self.bpe.encode("\n"));
        }
        let input_tokens = self.turn(&mut ids, "user", input);
        self.answer(&mut ids);
        (ids, input_tokens)
    }

    /// Appends a whole turn and returns how many tokens its text took.
    fn turn(&self, ids: &mut Vec<u32>, role: &str, text: &str) -> usize {
        ids.push(self.start);
        ids.extend(self.bpe.encode(&format!("{role}\n")));
        let text = self.bpe.encode(text);
        let count = text.len();
        ids.extend(text);
        ids.push(self.end);
        ids.extend(self.bpe.encode("\n"));
        count
    }

    /// Opens the assistant's turn with an empty reasoning block.
    fn answer(&self, ids: &mut Vec<u32>) {
        ids.push(self.start);
        ids.extend(self.bpe.encode("assistant\n"));
        ids.push(self.think[0]);
        ids.extend(self.bpe.encode("\n\n"));
        ids.push(self.think[1]);
        ids.extend(self.bpe.encode("\n\n"));
    }

    fn run(&mut self, system: &str, input: &str, deadline: Instant) -> Result<String, Failure> {
        let (prompt, input_tokens) = self.prompt(system, input);
        let room = CONTEXT.saturating_sub(prompt.len());
        if room < 16 {
            return Err(Failure::Message(
                "This text is too long for the on-device text model.",
            ));
        }
        // A short question can need a long answer.
        let most = (input_tokens * 2).max(1024).min(room);
        self.weights.clear_kv_cache();
        let mut position = 0;
        let mut next = prompt;
        let mut answer = Vec::new();
        loop {
            if Instant::now() > deadline {
                return Err(Failure::Message("The on-device text model took too long."));
            }
            let tokens = Tensor::new(next.as_slice(), &self.device)?.unsqueeze(0)?;
            let logits = self.weights.forward(&tokens, position)?.squeeze(0)?;
            position += next.len();
            let token = logits.argmax(0)?.to_scalar::<u32>()?;
            if self.stops.contains(&token) {
                break;
            }
            answer.push(token);
            if answer.len() >= most {
                return Err(Failure::Message(
                    "The on-device text model's answer ran too long.",
                ));
            }
            next = vec![token];
        }
        Ok(strip_thinking(&self.bpe.decode(&answer)).to_owned())
    }
}

/// Takes `<input>…</input> <output>…</output>` example pairs, and an `Examples:`
/// heading, out of instructions.
fn split_examples(instructions: &str) -> (String, Vec<(String, String)>) {
    let mut text = String::new();
    let mut examples = Vec::new();
    let mut rest = instructions;
    while let Some(start) = rest.find("<input>") {
        let body = &rest[start + "<input>".len()..];
        let Some((input, after)) = body.split_once("</input>") else {
            break;
        };
        let Some(after) = after.trim_start().strip_prefix("<output>") else {
            break;
        };
        let Some((output, after)) = after.split_once("</output>") else {
            break;
        };
        text.push_str(&rest[..start]);
        examples.push((input.trim().to_owned(), output.trim().to_owned()));
        rest = after;
    }
    text.push_str(rest);
    if examples.is_empty() {
        return (instructions.to_owned(), examples);
    }
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines().filter(|line| line.trim() != "Examples:") {
        if !(line.trim().is_empty() && lines.last().is_some_and(|last| last.trim().is_empty())) {
            lines.push(line);
        }
    }
    (lines.join("\n").trim().to_owned(), examples)
}

/// Drops a reasoning block if the model wrote one anyway.
fn strip_thinking(text: &str) -> &str {
    match text.rfind("</think>") {
        Some(end) => &text[end + "</think>".len()..],
        None => text,
    }
    .trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_small_permissive_and_safe_to_build_paths_from() {
        let models = catalog();
        assert!((3..=5).contains(&models.len()));
        for model in models {
            assert_eq!(model.license, "apache-2.0");
            assert_eq!(model.sha256.len(), 64);
            assert_eq!(model.revision.len(), 40);
            assert!(model.size > 100_000_000);
            assert!(model.filename.ends_with(".gguf") && !model.filename.contains(['/', '\\']));
            assert!(!model.repository.contains("..") && model.repository.matches('/').count() == 1);
            assert!(
                local::find(&model.id).is_none(),
                "{} is also a speech model",
                model.id
            );
        }
        for memory in [None, Some(4 << 30), Some(8 << 30), Some(64 << 30)] {
            assert!(find(recommended(memory)).is_some());
        }
    }

    #[test]
    fn recommends_bigger_models_for_more_memory() {
        let size = |memory| find(recommended(memory)).unwrap().size;
        assert!(size(Some(4 << 30)) < size(Some(12 << 30)));
        assert!(size(Some(12 << 30)) < size(Some(32 << 30)));
        assert_eq!(recommended(None), recommended(Some(1 << 30)));
        assert!(total_memory().is_some_and(|memory| memory > 1 << 28));
    }

    #[test]
    fn examples_become_separate_turns() {
        let prompt = crate::cleanup::system_prompt(&crate::cleanup::instructions(
            crate::cleanup::Strength::Standard,
        ));
        let (system, examples) = split_examples(&prompt);
        assert_eq!(examples.len(), 3);
        assert_eq!(examples[1].0, "we need eggs uh milk and bread");
        assert_eq!(examples[1].1, "We need:\n- Eggs\n- Milk\n- Bread");
        assert!(!system.contains("<input>") && !system.contains("Examples:"));
        assert!(
            system.contains("keep only the correction")
                && system.ends_with("Return only the cleaned text.")
        );
        assert!(!system.contains("\n\n\n"));
        let plain = "Fix this. <input>unfinished";
        assert_eq!(split_examples(plain), (plain.to_owned(), Vec::new()));
    }

    #[test]
    fn strips_a_reasoning_block() {
        assert_eq!(strip_thinking("<think>\nhmm\n</think>\n\nHello."), "Hello.");
        assert_eq!(strip_thinking("  Hello.\n"), "Hello.");
    }

    /// Downloads the smallest model and cleans up a dictation with it, so CI runs it
    /// on its own with `-- --ignored`.
    #[test]
    #[ignore = "downloads about 640 MB"]
    fn downloads_and_cleans_up_with_the_smallest_text_model() {
        use crate::cleanup::{self, Strength};
        use std::sync::atomic::AtomicBool;
        let model = find("qwen3-0.6b").unwrap();
        let already_installed = local::installed(model);
        local::download(model, &[], &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(local::installed(model));
        let system = cleanup::system_prompt(&cleanup::instructions(Strength::Standard));
        let input =
            "so the the main problem is that uh the server keeps crashing when we we deploy";
        let started = Instant::now();
        preload(model);
        println!("loaded in {:?}", started.elapsed());
        let started = Instant::now();
        let answer = generate(model, &system, input, Duration::from_secs(120)).unwrap();
        println!("cleaned in {:?}: {answer}", started.elapsed());
        let lower = answer.to_lowercase();
        assert!(lower.contains("server keeps crashing"), "{answer}");
        assert!(
            !lower.contains(" uh ") && !lower.contains("the the"),
            "{answer}"
        );
        assert!(cleanup::plausible(input, &answer));

        if !already_installed {
            delete(model).unwrap();
            assert!(!local::installed(model));
            assert!(loaded().is_none());
        }
    }
}
