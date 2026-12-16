//! Words appear while you speak: an on-device model transcribes the audio so far
//! now and then during a recording. Only the final transcript is ever pasted.

use crate::audio::Recording;
use crate::local::{self, CatalogModel};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use transcribe_cpp::CancelToken;

/// The pause between one preview finishing and the next starting, so the
/// processor isn't busy with previews the whole time.
const PAUSE: Duration = Duration::from_millis(1200);

pub struct LivePreview {
    model: &'static CatalogModel,
    vocabulary: Arc<[String]>,
    languages: Arc<[String]>,
    post: Arc<dyn Fn(String) + Send + Sync>,
    cancel: CancelToken,
    busy: Arc<AtomicBool>,
    next: Arc<Mutex<Instant>>,
}

impl LivePreview {
    pub fn new(
        model: &'static CatalogModel,
        vocabulary: &[String],
        languages: &[String],
        post: impl Fn(String) + Send + Sync + 'static,
    ) -> Self {
        Self {
            model,
            vocabulary: vocabulary.into(),
            languages: languages.into(),
            post: Arc::new(post),
            cancel: CancelToken::new(),
            busy: Arc::new(AtomicBool::new(false)),
            next: Arc::new(Mutex::new(Instant::now() + PAUSE)),
        }
    }

    /// Starts a preview of the audio so far, unless the last one is still running
    /// or finished only a moment ago.
    pub fn tick(&self, recording: &Recording) {
        let due = self.next.lock().is_ok_and(|next| Instant::now() >= *next);
        if !due || self.cancel.is_cancelled() || self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let audio = recording.snapshot();
        let (model, cancel, busy, next, post) = (
            self.model,
            self.cancel.clone(),
            Arc::clone(&self.busy),
            Arc::clone(&self.next),
            Arc::clone(&self.post),
        );
        let (vocabulary, languages) = (Arc::clone(&self.vocabulary), Arc::clone(&self.languages));
        let started = std::thread::Builder::new()
            .name("live-preview".into())
            .spawn(move || {
                if let Some(text) = audio().and_then(|clip| {
                    local::preview(model, &clip.wav, &vocabulary, &languages, &cancel)
                }) {
                    post(text);
                }
                if let Ok(mut next) = next.lock() {
                    *next = Instant::now() + PAUSE;
                }
                busy.store(false, Ordering::Release);
            });
        if started.is_err() {
            self.busy.store(false, Ordering::Release);
        }
    }
}

impl Drop for LivePreview {
    /// Stops a preview in progress, so the final transcript can start at once.
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
