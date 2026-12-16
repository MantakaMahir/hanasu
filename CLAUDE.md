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

Audio and video files have their own thread, so dictation keeps working while they transcribe. `media.rs` decodes with symphonia (plus symphonia-opus), resamples to 16 kHz mono, and cuts chunks of 45–90 s at the quietest moment, so a long file never sits in memory whole. It posts `Event::Workspace` updates. `src/app/workspace.rs` (a child module of `app`) owns the queue, Notes, and the Notes shortcut; `workspace.rs` holds their dashboard commands and the TXT, Markdown, and SRT export. Timestamps live in the transcript text as `[HH:MM:SS]` markers, and the exports read them back. Dashboard commands from `workspace::Command` reach `App` through the `#[serde(untagged)]` last variant of `dashboard::Command`.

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

On Linux, global shortcuts, auto-paste, and the pill work only under X11. On Wayland the app falls back to recording from Home and copying to the clipboard.

### Dashboard ↔ Rust

`src/dashboard.rs` serves `ui/` from memory through a custom `hanasu://` protocol (`asset()` uses `include_bytes!`). A new file in `ui/` must be added to that match, and UI edits require a rebuild. The CSP is `script-src 'self'; style-src 'self'`, so inline scripts and inline styles do not run.

- JS → Rust: `send(type, attrs)` in `ui/app.js` posts JSON that deserializes into the `Command` enum (`serde` tag `type`, snake_case). `App::dashboard_command` handles it. Messages over 16 KB are dropped.
- Rust → JS: `Dashboard::event(kind, data)` calls `window.hanasuReceive({type, data})`.

Adding a dashboard feature means touching `Command` in `dashboard.rs`, `dashboard_command` in `app.rs`, and the sender/receiver in `ui/app.js`. Notes and the file queue live in `ui/notes.js` and `ui/files.js`, loaded after `app.js` (they share its globals and wrap `window.hanasuReceive`). Files dropped on the window arrive through wry's drag-and-drop handler in `dashboard.rs`. `ui/words.js` also loads after `app.js` the same way, for the Stats view, replacements, transcript corrections, and the language switch.

### Transcription providers

`transcription.rs` has three `Source`s:

- **ChatGPT**: `chatgpt.rs` runs the browser sign-in itself (the same OAuth PKCE flow and client ID as the Codex CLI, with a loopback listener on port 1455 or 1457, or a device code typed into OpenAI's page when both ports are taken), stores the single-use refresh token in the credential store, and keeps access tokens in memory. `transcription.rs` then calls an undocumented ChatGPT transcription endpoint. Every refresh returns a new refresh token that must be saved before use. No Codex install is involved. Saved settings and the dashboard use the provider name `chatgpt`; `codex` is still accepted when loading old settings.
- **Custom**: any OpenAI-compatible `/audio/transcriptions` endpoint (multipart WAV in, JSON `text` out). URLs must be HTTPS, or HTTP only for loopback.
- **Local**: `local.rs` runs a GGUF model on the CPU through `transcribe-cpp` (built from C++ source, so CMake and a C++ toolchain are required). `assets/models.json` is the model list, derived from Handy's catalog with pinned revisions and SHA-256. Models download on request into the shared Hugging Face cache, which Handy also uses. `.cargo/config.toml` pins a portable AVX2 CPU target; without it the engine is tuned to the build machine and can crash elsewhere.

`cargo test --locked downloads_transcribes -- --ignored` downloads two small models and transcribes a real clip. CI runs it on every platform.

Cleanup ("Styles") is a separate OpenAI-compatible chat endpoint applied to the transcript text. If it fails, the original transcript is kept.

### Edit by voice, quick edits, and the assistant

`assist.rs` holds the shared logic: `AssistOptions` (saved as `Settings::assist`), the instruction builders, `spoken_file_names()`, `is_code_app()`, and `rewrite(client, backend, instructions, text)`, the one function that sends text to the cleanup backend (`assist::Backend`). A new cleanup backend, such as an on-device model, is another `Backend` variant handled in `rewrite()`.

`src/app/assist_flow.rs` drives the flows from `App` (it is a child module, so it uses `App`'s private fields). Shortcut slots 2 to 4 in `App::registered` and `Settings::hotkeys()` are edit, assistant, and quick edit (`assist::Mode::for_slot`). Edit and the assistant record like dictation, but the worker returns the plain transcript; `assist_transcript()` takes it before `handle_transcript()` and a `rewrite` thread posts `Event::Rewritten`. The selection is read on the UI thread by a `delivery::Grab` (copy keystroke after the shortcut keys are released, then the clipboard text is put back) advanced from `tick()`. Dictation context, code rules, and **Write in** ride on the `Job` as `JobAssist`; the worker waits up to two seconds for the selection before cleanup, and `tick()` holds any paste while a grab is running so the two never share the clipboard. Dictation context skips the selection in code editors and terminals, where Ctrl+C with nothing selected copies a line or stops a command.

### Hanasu Pro

`license.rs` checks license keys offline against an Ed25519 public key. `scripts/license.mjs` issues them with a private key that stays outside the repository. Pro features must run on the user's computer or their own provider: Hanasu never hosts transcription or cleanup. Features that are free today stay free. The first Pro feature is a cleanup style per app (`Settings::app_styles`, matched by `delivery::focused_app()` when recording starts).

### Storage

- `settings.rs`: `Settings` persisted as JSON. API keys are not in that file; they are stored per endpoint URL in Windows Credential Manager or the Linux Secret Service keyring. The ChatGPT sign-in uses the same store through `read_secret`/`save_secret`.
- `library.rs`: history, dictionary (with stars and use counts), replacement rules, snippets, stats, and optional saved recordings under the data directory.
- `words.rs`: text rules run in `worker()` after transcription and cleanup: replacement rules and inline snippets matched as whole phrases, Markdown snippets rendered to HTML (pasted next to plain text by each `delivery` module), and suggestions from a corrected transcript.
- `stats.rs`: per-day totals and words per app. Days follow the time zone the dashboard reports. App names are recorded only while history is on.
- `transfer.rs`: export of the dictionary, rules, and snippets as JSON, and import of JSON, CSV, or text word lists.
- `notes.rs`: notes in `notes.json` under the data directory. The dashboard sends note text in parts (`notes::Draft`) to stay under the 16 KB message limit.

### Updater

`updater.rs` decides how the running copy was installed (`Package::current()`: Setup, Portable, or Deb) and returns `None` when self-update must stay off, such as for a Microsoft Store (MSIX) install. It reads `updates.json` from the project website and GitHub releases, and verifies SHA-256 before installing.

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
