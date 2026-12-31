# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

Hanasu is a push-to-talk dictation app for Windows, Linux, and Apple Silicon Macs: one Rust binary (`hanasu-dictation`) that embeds an HTML/CSS/JS dashboard and shows it in the system WebView (WebView2 on Windows, WebKitGTK on Linux, WebKit on macOS). It was previously called "Flow"; several on-disk and OS identifiers still use the old names on purpose (see "Legacy identifiers").

## Commands

```sh
cargo build --locked --release          # target/release/hanasu-dictation[.exe]
cargo test --locked                     # all tests
cargo test --locked <name_substring>    # one test, e.g. cargo test --locked release_notes
cargo test --locked settings::tests::   # one module's tests
cargo clippy --locked --all-targets -- -D warnings   # CI fails on any warning
```

- Windows builds need an x64 Visual Studio Developer PowerShell (C++ Build Tools, CMake, Windows SDK); `build.rs` compiles `assets/settings.rc` and the app manifest.
- Linux builds need the apt packages listed in the README (GTK 3, WebKitGTK 4.1, Ayatana AppIndicator, ALSA, PulseAudio, OpenSSL, D-Bus).
- Packaging runs after a release build and writes to `target/packages/`:
  - `./scripts/package-windows.ps1` builds the Inno Setup installer and the portable EXE.
  - `bash scripts/package-linux.sh` builds the `.deb`.
  - `bash scripts/package-macos.sh` builds `Hanasu.app` in a `.dmg` with an ad-hoc signature.
  - `./scripts/package-store.ps1 -IdentityName … -Publisher … -PublisherDisplayName …` builds the Microsoft Store MSIX.
- CI (`.github/workflows/desktop.yml`) runs test, clippy, and packaging on Windows x64, Ubuntu x64, Ubuntu ARM64, and Apple Silicon. A manual run can build only macOS (`gh workflow run desktop.yml -f platform=macOS`); it also opens the app and saves a screenshot. Code behind `#[cfg(target_os = "linux")]` is not compiled on a Windows machine, so a local build only checks one platform's half.

There is no JS build step, bundler, or `package.json`. `ui/` is plain files.

## Architecture

### One event loop, one worker thread

`src/app.rs` holds `App`, the single state machine for the whole app. Everything reaches it as an `Event` (hotkey press/release, tray menu, dashboard command, background results) and is handled in `App::handle`. Recording state is the `Phase` enum (`Idle → Listening → Transcribing → Delivering`).

Background threads never touch `App`. They post an `Event` through a `Waker`, which wakes the UI thread. The main one is `worker()` in `app.rs`: it receives a `Job`, records from the microphone (or loads a WAV), transcribes, applies snippets, optionally runs cleanup, and posts `Event::Finished`. ChatGPT sign-in checks, update checks, and device enumeration follow the same post-an-event pattern.

Recording audio is resampled to 16 kHz mono as it arrives (`audio::Recording::collect`, called from the worker every 100 ms), so a 30-minute recording (`MAX_RECORDING`) holds about 58 MB, not its native-rate audio. It reuses the streaming resampler from `media.rs` (`media::Resample`). `clip.rs` holds the pure audio logic: quiet-speech gain, silence detection, splitting recordings over 60 seconds into 30–60 second pieces at pauses, and joining the pieces' text. Each piece is a separate request, and request timeouts grow with the audio length unless the client was built `with_request_timeout()` (the file queue does that).

`recovery.rs` writes the recording to `unfinished/<id>.pcm` in the data directory while it records. `App::settle_spool` deletes it once the text is pasted, copied, or saved to History, and keeps it after a failure or crash; History lists kept files under Unfinished dictations.

Double-tapping the dictation shortcut sets `ShortcutPress::hands_free`. In Hold mode a quick tap waits `DOUBLE_TAP` (`App::tap_stop`) before it stops recording, to see whether a second tap follows. A chosen mouse button posts the same hotkey events with the id `MOUSE_SHORTCUT`: through a low-level mouse hook in `src/app/windows_mouse.rs`, and a passive X11 button grab in `src/app/linux_mouse.rs`. macOS and Wayland hide the option.

Audio and video files have their own thread, so dictation keeps working while they transcribe. `media.rs` decodes with symphonia (plus symphonia-opus), resamples to 16 kHz mono, and cuts chunks of 45–90 s at the quietest moment, so a long file never sits in memory whole. It posts `Event::Workspace` updates. `src/app/workspace.rs` (a child module of `app`) owns the queue; `workspace.rs` holds its dashboard commands and the TXT, Markdown, and SRT export. Timestamps live in the transcript text as `[HH:MM:SS]` markers, and the exports read them back. Dashboard commands from `workspace::Command` reach `App` through the `#[serde(untagged)]` last variant of `dashboard::Command`.

Errors shown to the user are `&'static str` throughout (`Result<T, &'static str>`). Write them as complete user-facing sentences.

### Platform split

Platform code is selected with `#[path]` attributes, so both variants expose the same names:

| Module | Windows | Linux |
| --- | --- | --- |
| `app::platform` (event loop, `Desktop`, `Waker`, single instance, autostart) | `src/app/windows.rs`, a raw Win32 message loop | `src/app/unix.rs`, a `tao` event loop |
| `delivery` (clipboard and paste into the focused app) | `src/delivery.rs` | `src/unix/delivery.rs` + `delivery_linux.rs` (X11 via `x11rb`) |
| `status` (floating pill) | `src/status.rs`, drawn with GDI | `src/unix/status.rs`, a WebView showing `ui/pill.html` |

The top-level `src/delivery.rs` and `src/status.rs` are the Windows implementations, not shared code. Other modules (`settings.rs`, `audio.rs`, `updater.rs`, `dashboard.rs`) mix both platforms inline with `#[cfg]`. A change to shared behavior usually needs both sides edited.

On Windows, `RegisterHotKey` refuses combinations the system reserves, such as Ctrl+Win+Space. `src/app/windows_hook.rs` handles those with a low-level keyboard hook that runs only while such a shortcut is set or a shortcut field has focus.

macOS shares the Linux `tao` files. Only `src/app/{linux,macos}.rs` and `src/unix/delivery_{linux,macos}.rs` differ, plus `#[cfg]` blocks in `src/unix/status.rs`. Pasting on a Mac needs the Accessibility permission, the pill has no buttons there, and self-update is off.

On Linux, Hanasu can only listen for global shortcuts itself under X11. `delivery::x11_display()` opens XWayland under Wayland, so the pill can still place itself and the clipboard can be set from the background. On GNOME under Wayland, Hanasu adds its shortcuts to GNOME's custom keybindings instead (`src/app/linux.rs`):

- `set_system_shortcut()` binds dictation to the `toggle-recording` GApplication action, which posts `Command::ToggleSystemShortcut`. That starts a recording as if a shortcut were pressed, so the result is pasted. The Home button posts `ToggleRecording` and only copies.
- `set_system_action(slot, …)` binds the extra actions in `ASSIST_ACTIONS`: Rewrite by voice (2), Ask Hanasu (3), and the meeting shortcut (`MEETING_SLOT`, 4). Each posts `Command::ToggleAssist { slot }`; slot 4 goes to `toggle_meeting_shortcut()`. `save_meeting_shortcut()` uses it when `shortcut_limit()` is set and `system_shortcut()` is available, and the meetings state then reports no `shortcut_limit`, so the field stays enabled.
- Paste on Wayland goes through the RemoteDesktop desktop portal (`portal` in `src/unix/delivery_linux.rs`, using the `dbus` crate): `Target::wayland()` has no window, and `paste()` presses the paste keys through a portal session on a `paste` thread. GNOME asks once; the restore token is kept in `paste-permission` in the data directory, and each session is closed right after the keys so the desktop's indicator goes away. Wayland can't report which app has focus or which keys are held, so the paste goes wherever the keys land. Selected text can't be read there, so Rewrite by voice writes new text instead.
- `system_shortcut` in the dashboard state is `null` where none of this is possible, and other Wayland desktops fall back to recording from Home and copying.

### Dashboard ↔ Rust

`src/dashboard.rs` serves `ui/` from memory through a custom `hanasu://` protocol (`asset()` uses `include_bytes!`). A new file in `ui/` must be added to that match, and UI edits require a rebuild. The CSP is `script-src 'self'; style-src 'self'`, so inline scripts and inline styles do not run.

- JS → Rust: `send(type, attrs)` in `ui/app.js` posts JSON that deserializes into the `Command` enum (`serde` tag `type`, snake_case). `App::dashboard_command` handles it. Messages over 16 KB are dropped.
- Rust → JS: `Dashboard::event(kind, data)` calls `window.hanasuReceive({type, data})`.

Adding a dashboard feature means touching `Command` in `dashboard.rs`, `dashboard_command` in `app.rs`, and the sender/receiver in `ui/app.js`. The file queue lives in `ui/files.js`, loaded after `app.js` (it shares its globals and wrap `window.hanasuReceive`). Files dropped on the window arrive through wry's drag-and-drop handler in `dashboard.rs`. `ui/words.js` also loads after `app.js` the same way, for the Stats view, replacements, transcript corrections, and the language switch.

### Transcription providers

`transcription.rs` has three `Source`s:

- **ChatGPT**: `chatgpt.rs` runs the browser sign-in itself (the same OAuth PKCE flow and client ID as the Codex CLI, with a loopback listener on port 1455 or 1457, or a device code typed into OpenAI's page when both ports are taken), stores the single-use refresh token in the credential store, and keeps access tokens in memory. `transcription.rs` then calls an undocumented ChatGPT transcription endpoint. Every refresh returns a new refresh token that must be saved before use. No Codex install is involved. Saved settings and the dashboard use the provider name `chatgpt`; `codex` is still accepted when loading old settings.
- **Custom**: any OpenAI-compatible `/audio/transcriptions` endpoint (multipart WAV in, JSON `text` out). URLs must be HTTPS, or HTTP only for loopback.
- **Local** (the default for new installs; saved settings keep their provider): `local.rs` runs a GGUF model on the CPU through `transcribe-cpp` (built from C++ source, so CMake and a C++ toolchain are required). `assets/models.json` is the model list, derived from Handy's catalog with pinned revisions and SHA-256. Models download on request into the shared Hugging Face cache, which Handy also uses. `.cargo/config.toml` pins a portable AVX2 CPU target; without it the engine is tuned to the build machine and can crash elsewhere. The one marked `"engine": "tinyasr"` runs through `tiny.rs` instead, on the pure Rust engine in `vendor/tinyasr` (see its README to update it). It is shown as one model but made of 38 parts, listed in `assets/tinyasr.json`, that each know one language or a few related ones. `tiny.rs` hears the language of a recording (among the preferred languages, if any are chosen), downloads the part for it if it is missing, and remembers the language for the next recording. `local.rs` downloads and deletes the parts with the small files they share.

`cargo test --locked downloads_transcribes -- --ignored` downloads two small models and transcribes a real clip. CI runs it on every platform.

### Pro, the trial, and modes

`Settings::has_pro()` is the only check for paid features: an active license, or the 14-day trial (`trial_started`, set once by `Command::StartTrial`). The trial is not synced or exported. When it ends, saved Pro settings stay but do nothing, and `trial_just_ended()` makes the dashboard say so once.

`modes.rs` holds `VoiceMode` and its limits, and `src/app/mode_flow.rs` its shortcuts. They are registered apart from the fixed slots in `App::registered`, and only while Pro is on. `Trigger` says what started a dictation. A `Trigger::Mode` job skips app styles and always carries a `JobAssist` with `any_length`, because its instructions may ask for a summary or a list.

### Terminals

`delivery::Target` knows whether the focused window is a terminal. `words::terminal_line()` flattens the text to one line without control characters, so a paste never runs a command. `scripts/test-terminals.*` paste into real terminals and take over the keyboard, so run them only in CI (`terminals.yml`).

### Edit by voice, quick edits, and the assistant

`assist.rs` holds the shared logic: `AssistOptions` (saved as `Settings::assist`), the instruction builders, `spoken_file_names()`, `is_code_app()`, and `rewrite(client, backend, instructions, text)`, the one function that sends text to the cleanup backend (`assist::Backend`). A new cleanup backend, such as an on-device model, is another `Backend` variant handled in `rewrite()`.

`src/app/assist_flow.rs` drives the flows from `App` (it is a child module, so it uses `App`'s private fields). Shortcut slots 2 to 4 in `App::registered` and `Settings::hotkeys()` are edit, assistant, and quick edit (`assist::Mode::for_slot`). Edit and the assistant record like dictation, but the worker returns the plain transcript; `assist_transcript()` takes it before `handle_transcript()` and a `rewrite` thread posts `Event::Rewritten`. The selection is read on the UI thread by a `delivery::Grab` (copy keystroke after the shortcut keys are released, then the clipboard text is put back) advanced from `tick()`. Dictation context, code rules, and **Write in** ride on the `Job` as `JobAssist`; the worker waits up to two seconds for the selection before cleanup, and `tick()` holds any paste while a grab is running so the two never share the clipboard. Dictation context skips the selection in code editors and terminals, where Ctrl+C with nothing selected copies a line or stops a command.
Cleanup ("Styles") runs the transcript text through a `TextBackend` (`transcription.rs`), chosen by `Settings::cleanup_engine`: an OpenAI-compatible chat endpoint, the undocumented ChatGPT responses route (`chatgpt::RESPONSES_URL`) when ChatGPT is the provider and no endpoint is saved, or an on-device text model. `Settings::text_backend()` builds it from the settings, and `TranscriptionClient::run_text(backend, instructions, text, limit)` runs any instruction over text with it, so other text features should use that pair. `cleanup.rs` holds the built-in Clean instruction at three strengths and `plausible()`: if cleanup fails, times out, or returns something empty or far off in length, the original transcript is kept.

On-device text models live in `textmodel.rs`: Qwen3 GGUF files from `assets/text-models.json` (pinned revision and SHA-256), downloaded with the same code and cache as the speech models. They run with candle (pure Rust, no CMake), on the CPU, or with Metal on a Mac, falling back to the CPU if Metal fails. The tokenizer is read from the GGUF file (`textmodel/bpe.rs`). The loaded model stays in memory between dictations and is unloaded on delete. `cargo test --locked --release downloads_and_cleans_up -- --ignored` downloads the smallest model and cleans up a sentence; CI runs it on every platform, in release mode because candle is far too slow unoptimized.

### Hanasu Pro

`license.rs` checks license keys offline against an Ed25519 public key. `scripts/license.mjs` issues them with a private key that stays outside the repository. Pro features must run on the user's computer or their own provider: Hanasu never hosts transcription or cleanup. Features that are free today stay free. The first Pro feature is a cleanup style per app (`Settings::app_styles`, matched by `delivery::focused_app()` when recording starts).

### Storage

- `settings.rs`: `Settings` persisted as JSON. API keys are not in that file; they are stored per endpoint URL in Windows Credential Manager or the Linux Secret Service keyring. The ChatGPT sign-in uses the same store through `read_secret`/`save_secret`.
- `library.rs`: history, dictionary (with stars and use counts), replacement rules, snippets, stats, and optional saved recordings under the data directory.
- `words.rs`: text rules run in `worker()` after transcription and cleanup: replacement rules and inline snippets matched as whole phrases, Markdown snippets rendered to HTML (pasted next to plain text by each `delivery` module), and suggestions from a corrected transcript.
- `stats.rs`: per-day totals and words per app. Days follow the time zone the dashboard reports. App names are recorded only while history is on.
- `transfer.rs`: export of the dictionary, rules, and snippets as JSON, and import of JSON, CSV, or text word lists.
- `sync.json`: what this computer knows about synced and team items (see below).

### Sync and the team folder

`sync.rs` holds the file format and merge logic; `src/app/syncing.rs` connects it to `App`. Each computer writes `<device>.hanasu-sync` (team folders: `.hanasu-team`) into the chosen folder and reads every other file there. A file is a map of per-item records (`word:…`, `snippet:…`, `prompt:…`, `app_style:…`, `pref:…`, `history:…`) with a millisecond timestamp, the writing device, and an optional value; a missing value is a deletion. Merging keeps the newer record per item, so it's safe to repeat and to read damaged or conflicted copies. The local view lives in `sync.json` in the data directory. A `sync` thread runs each round and asks for one every 30 seconds; `App` diffs a snapshot of the library and settings against the ledger, and only applies a merge if nothing changed locally meanwhile. Optional encryption uses Argon2id and XChaCha20-Poly1305; the passphrase is in the credential store (`hanasu-sync-passphrase`). API keys, sign-ins, and the license are never in a snapshot.

### Live preview

With `DictationOptions::live_preview` and an on-device model, `live.rs` transcribes `Recording::snapshot()` on a background thread while recording, one run at a time with a pause between runs, and posts `Event::LiveText`. Previews use a `CancelToken`, which is cancelled before the final transcript, and are skipped for models without `Feature::Cancellation`. The Windows pill widens to show the text; the Linux and Mac pill (`ui/pill.html`) shows it in place of the level bars.

### Updater

`updater.rs` decides how the running copy was installed (`Package::current()`: Setup, Portable, or Deb) and returns `None` when self-update must stay off, such as for a Microsoft Store (MSIX) install. It reads `updates.json` from the project website and GitHub releases, and verifies SHA-256 before installing.

### Meetings and MCP

`src/meetings/` holds meeting notes: `capture.rs` records the microphone and the computer's sound (WASAPI loopback on Windows, the PulseAudio monitor of the default sink on Linux, a Core Audio tap on macOS 14.6+) into two 16 kHz WAV tracks that are written as they grow; `transcribe.rs` cuts them at pauses (`chunks.rs`) and transcribes with the same `Source` as dictation; `speakers.rs` optionally splits "Others" with the Sortformer diarization model through transcribe-cpp; `assist.rs` writes summaries and answers through one `(instructions, text) -> text` function backed by the cleanup endpoint. Meetings live in `<data>/meetings/<id>/`. `src/app/meetings_ui.rs` is the `App` glue (`Event::Meeting`, `Command::Meeting`), `ui/meetings.js` is the view for both Meetings and Ask, and `ui/meeting-text.js` holds its Markdown, summary editor, find, and copy. Ask sends `Request::Chat`, and `chats.rs` keeps the answers in `<data>/meetings/chats.json`; a chat whose ID is a meeting's ID belongs to that meeting's Ask tab. `assist::link_times` turns sources such as `[M2 12:34]` into `[12:34](meeting/<id>/<start_ms>)` links.

`echo.rs` takes the other track out of each microphone piece before it is transcribed, and `made_up.rs` drops lines that models invent in silence. After transcription, `Meeting::hide_echoes` moves microphone lines that repeat the other track into `echoes`, `Meeting::name_callers` applies names from the call app (`callnames/`, read on Windows through UI Automation), then speakers are split, then `App::auto_summarize` writes the summary and title. Auto-summary must stay skipped when transcription is on-device but the cleanup model is not, so text never leaves the computer by surprise. `calls.rs` (Windows only) reads which apps hold the microphone from the registry; `windows.rs` shows the offer to record as a notification. Pausing stops the `Clock` in `capture.rs`, so both tracks stay aligned; recording more of a meeting appends to both tracks from the same moment.

Speaker keys tell which track a line came from (`store::from_microphone`): `you` and `room-N` are the microphone, everything else is the other side. An uploaded file is stored as the second track. Transcribing again collects the new lines in `retakes` and replaces the old transcript only when it is complete. `store::load_all` leaves out meetings in the trash, so search, Ask, and MCP never see them.

`hanasu-dictation mcp` (`src/mcp.rs`) is a stdio MCP server with read-only meeting tools. It refuses every tool call unless "Let AI assistants read your meetings" is on, and it must never print anything but protocol messages to stdout.

## Legacy identifiers

These keep existing installs working. Do not rename them:

- Windows data directory `%LOCALAPPDATA%\DesktopDictation`, mutex `Local\DesktopDictation-e4d221c7`, window class `DesktopDictationHost`.
- Linux data and config directories named `Flow` (`~/.local/share/Flow`, `~/.config/Flow/settings.json`).
- Legacy credential names in `settings.rs`.

## Releasing

A version bump touches more than `Cargo.toml`:

- `release_notes()` in `src/app.rs` needs an arm for the new version (shown as "What's new" after upgrade).
- README download links and the one-paste install blocks hardcode the version tag.
- `Cargo.lock` must be updated, since every command uses `--locked`.
- Signed Windows builds come from the manually triggered workflow described in `docs/windows-signing.md`. Signing changes the bytes, so checksums and `updates.json` must be generated from the final signed files.
- Regenerate `THIRD-PARTY-LICENSES.txt` (config in `scripts/licenses.toml` and `scripts/licenses.hbs`) when dependencies change.

## Git remotes

`origin` is the private development repo (`MantakaMahir/flow-windows`). `public` is the published repo (`MantakaMahir/hanasu`), which is what `Cargo.toml`, the updater, the README links, and the signing workflow point at.

## Design

`PRODUCT.md` and `DESIGN.md` define the product scope and the visual system (palette tokens in `ui/app.css`, dark by default with a light theme, Inter bundled). Read them before changing the dashboard. `docs/desktop-dashboard.md` records the layout intent for Home.
