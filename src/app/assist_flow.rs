//! Edit by voice, quick edits, the assistant, and dictation context, driven by `App`.
//!
//! The selection is read on the UI thread after the shortcut keys are released, because the
//! copy keystroke and the clipboard belong there. The cleanup request runs on its own thread
//! and comes back as `Event::Rewritten`.

use super::{platform, App, Event, Feedback, Job, Phase, ShortcutPress, Trigger};
use crate::assist::{self, AssistOptions, Context, Extras, JobAssist, Mode};
use crate::delivery::{self, Grab, PendingDelivery, Target};
use crate::settings::Settings;
use crate::transcription::{TextBackend, TranscriptionClient};
use global_hotkey::hotkey::HotKey;
use std::sync::mpsc::{self, Sender};

#[derive(Default)]
pub(super) struct Flow {
    mode: Mode,
    backend: Option<TextBackend>,
    code: bool,
    context: Option<Context>,
    /// The spoken instruction or question, once transcribed.
    request: Option<String>,
    /// The selection once it was read, and `Some(None)` when nothing was selected.
    selection: Option<Option<String>>,
    /// Reading the selection in the focused app.
    grab: Option<Grab>,
    /// The window the edit started in, where the result is pasted.
    target: Option<Target>,
    /// Hands the selection to a dictation's cleanup.
    context_sender: Option<Sender<String>>,
}

impl Flow {
    /// Forgets the finished flow. A selection still being read keeps going so the
    /// clipboard is put back.
    pub(super) fn reset(&mut self) {
        let grab = self.grab.take();
        *self = Self {
            grab,
            ..Self::default()
        };
    }

    /// Whether the recording is an instruction or a question rather than dictation.
    pub(super) fn assisting(&self) -> bool {
        self.mode != Mode::Dictate
    }

    pub(super) fn reading(&self) -> bool {
        self.grab.is_some()
    }
}

pub(super) fn dashboard_state(registered: &[Option<HotKey>; 5]) -> serde_json::Value {
    serde_json::json!({
        "transforms": assist::TRANSFORMS
            .iter()
            .map(|(id, label, _)| serde_json::json!({"id": id, "label": label}))
            .collect::<Vec<_>>(),
        "available": [registered[2].is_some(), registered[3].is_some(), registered[4].is_some()],
    })
}

impl App {
    pub(super) fn start_assist(
        &mut self,
        press: ShortcutPress,
        mode: Mode,
    ) -> Result<(), &'static str> {
        if self.flow.reading() {
            return Err("Hanasu is still reading the selection. Try again in a moment.");
        }
        if self.update_installing {
            return Err("Wait for the Hanasu update to finish.");
        }
        let backend = self.settings.text_backend().ok_or(mode.needs_backend())?;
        let app = delivery::focused_app();
        let options = &self.settings.assist;
        let code = options.coding_help && app.as_deref().is_some_and(assist::is_code_app);
        let context = options.context.then(|| Context {
            title: delivery::focused_title(),
            app,
            selection: None,
        });
        self.flow = Flow {
            mode,
            backend: Some(backend),
            code,
            context,
            ..Flow::default()
        };
        if mode != Mode::Transform {
            return self.start(Some(press), Trigger::Dictation);
        }
        // A quick edit doesn't record. It reads the selection once the shortcut is released.
        self.flow.request = Some(String::new());
        self.paste_dictation = true;
        self.phase = Phase::Transcribing;
        self.show_status("Reading the selection…", false, None);
        self.begin_grab();
        Ok(())
    }

    /// Adds context, code rules, and translation to a dictation, or turns the recording
    /// into a plain transcript for edit by voice and the assistant.
    pub(super) fn assist_job(
        &mut self,
        mut job: Job,
        app: Option<&str>,
        trigger: Trigger,
    ) -> Result<Job, &'static str> {
        if self.flow.mode != Mode::Dictate {
            // The recording is an instruction or a question, not text to keep.
            job.cleanup = None;
            job.snippets.clear();
            job.keep_audio = false;
            return Ok(job);
        }
        let options = &self.settings.assist;
        // A mode has an output language of its own.
        let mode = match trigger {
            Trigger::Mode(id) => self.settings.mode(id),
            _ => None,
        };
        let language = match mode {
            Some(mode) => mode.language.as_deref(),
            None => options.write_in.as_deref(),
        }
        .and_then(assist::language_name);
        let extras = Extras {
            code: options.coding_help && app.is_some_and(assist::is_code_app),
            language,
            context: app.filter(|_| options.context).map(|app| Context {
                app: Some(app.into()),
                title: delivery::focused_title(),
                selection: None,
            }),
        };
        if extras.is_empty() && mode.is_none() {
            return Ok(job);
        }
        let backend = match &job.cleanup {
            Some(cleanup) => cleanup.backend.clone(),
            None if language.is_some() => self
                .settings
                .text_backend()
                .ok_or(assist::NEED_BACKEND_TRANSLATE)?,
            // Context and code rules only refine a cleanup that runs anyway.
            None => return Ok(job),
        };
        // In editors and terminals, Ctrl+C with nothing selected copies a line or stops a
        // command, so dictation context there leaves the selection out.
        let selection = extras
            .context
            .as_ref()
            .filter(|_| !app.is_some_and(assist::is_code_app))
            .map(|_| {
                let (sender, receiver) = mpsc::channel();
                self.flow.context_sender = Some(sender);
                receiver
            });
        job.assist = Some(JobAssist {
            backend,
            style: job
                .cleanup
                .as_ref()
                .map(|cleanup| cleanup.instructions.clone()),
            extras,
            selection,
            any_length: mode.is_some(),
        });
        Ok(job)
    }

    /// Called when a recording stops. Reads the selection that the edit or the context needs.
    pub(super) fn after_release(&mut self) {
        if self.flow.mode == Mode::Edit || self.flow.context_sender.is_some() {
            self.begin_grab();
        }
    }

    fn begin_grab(&mut self) {
        if self.flow.grab.is_some() {
            return;
        }
        self.flow.target = self.desktop.focused_target();
        // The copy keys would stop a command that is running in a terminal.
        match self.desktop.focused_target().filter(|to| !to.is_terminal()) {
            Some(target) => self.flow.grab = Some(Grab::new(target)),
            None => self.selection_read(None),
        }
    }

    pub(super) fn advance_grab(&mut self) {
        if let Some(grab) = &mut self.flow.grab
            && let Some(selection) = self.desktop.grab(grab)
        {
            self.flow.grab = None;
            self.selection_read(selection);
        }
    }

    fn selection_read(&mut self, selection: Option<String>) {
        let selection = selection.filter(|text| !text.trim().is_empty());
        if let Some(sender) = self.flow.context_sender.take()
            && let Some(text) = &selection
        {
            let _ = sender.send(text.clone());
        }
        if matches!(self.flow.mode, Mode::Edit | Mode::Transform)
            && self.flow.selection.is_none()
            && matches!(self.phase, Phase::Transcribing)
        {
            self.flow.selection = Some(selection);
            self.continue_flow();
        }
    }

    /// Takes the transcript of an instruction or question. Returns the result for regular
    /// dictation, or an error to show.
    pub(super) fn assist_transcript(&mut self, result: Feedback) -> Option<Feedback> {
        if self.flow.mode == Mode::Dictate {
            return Some(result);
        }
        match result {
            Ok(Some(transcript)) => {
                self.flow.request = Some(transcript.text);
                // A recording that reached its time limit ended without a release.
                if self.flow.mode == Mode::Edit && self.flow.selection.is_none() {
                    self.begin_grab();
                }
                self.continue_flow();
                None
            }
            Ok(None) => {
                self.complete("No speech was detected. Hold the shortcut and say what you want.");
                None
            }
            Err(error) => Some(Err(error)),
        }
    }

    /// Sends the request once the transcript and the selection are both ready.
    fn continue_flow(&mut self) {
        let mode = self.flow.mode;
        let Some(request) = self.flow.request.clone() else {
            return;
        };
        let selection = match mode {
            Mode::Assistant | Mode::Dictate => None,
            Mode::Edit | Mode::Transform => match &self.flow.selection {
                Some(selection) => selection.clone(),
                None => return,
            },
        };
        let context = self.flow.context.as_ref();
        let instructions = match (mode, &selection) {
            (Mode::Dictate, _) => return,
            (Mode::Assistant, _) => assist::assistant_instructions().to_owned(),
            (Mode::Edit, Some(_)) => assist::edit_instructions(&request, self.flow.code, context),
            (Mode::Edit, None) => assist::compose_instructions(self.flow.code, context),
            (Mode::Transform, None) => {
                self.complete(assist::NOTHING_SELECTED);
                return;
            }
            (Mode::Transform, Some(_)) => {
                match assist::transform_instructions(
                    &self.settings,
                    &self.settings.assist.transform,
                ) {
                    Some(instructions) => instructions,
                    None => {
                        self.complete(
                            "Choose a quick edit in Styles. Its saved prompt was deleted.",
                        );
                        return;
                    }
                }
            }
        };
        let text = selection.unwrap_or(request);
        let Some(backend) = self.flow.backend.take() else {
            return;
        };
        let waker = self.waker.clone();
        let spawned = std::thread::Builder::new()
            .name("rewrite".into())
            .spawn(move || {
                let result = TranscriptionClient::new()
                    .and_then(|client| assist::rewrite(&client, &backend, &instructions, &text));
                waker.post(Event::Rewritten(result));
            });
        if spawned.is_err() {
            self.complete("Couldn't start the edit. Try again.");
            return;
        }
        let status = if mode == Mode::Assistant {
            "Thinking…"
        } else {
            "Editing…"
        };
        self.show_status(status, false, None);
    }

    pub(super) fn rewritten(&mut self, result: Result<String, &'static str>) {
        if self.flow.mode == Mode::Dictate || !matches!(self.phase, Phase::Transcribing) {
            return;
        }
        let text = match result {
            Ok(text) => text,
            Err(error) => {
                self.log(error);
                self.complete(error);
                return;
            }
        };
        if self.flow.mode == Mode::Assistant {
            // The answer is shown and copied, never typed into the app.
            self.dashboard.event(
                "assistant_answer",
                serde_json::json!({"question": self.flow.request, "answer": text}),
            );
            self.dashboard.show();
            self.phase = Phase::Delivering(PendingDelivery::new(text, None));
            self.tick();
            return;
        }
        let text = match self.flow.selection.clone().flatten() {
            Some(selection) => assist::keep_edges(&selection, &text),
            None => text,
        };
        // Only the window the edit started in gets the text. If another window has focus by
        // now, the text waits on the clipboard.
        let target = self.flow.target.take();
        let target = target.filter(|target| self.may_paste(target));
        self.phase = Phase::Delivering(PendingDelivery::with_shortcut(
            text,
            target,
            self.settings.advanced.paste_shortcut,
        ));
        self.tick();
    }

    pub(super) fn save_assist(&mut self, assist: AssistOptions) -> Result<(), &'static str> {
        let assist = assist.normalized()?;
        // Where the system holds shortcuts (GNOME on Wayland), hand it these two as well.
        if platform::system_shortcut().is_some() {
            platform::set_system_action(2, &assist.edit_shortcut)?;
            platform::set_system_action(3, &assist.assistant_shortcut)?;
        }
        let result = self.update_settings(Settings {
            assist,
            ..self.settings.clone()
        });
        self.refresh_dashboard();
        result
    }
}
