# Hanasu

<!-- impeccable:product-schema 1 -->

## Platform

Windows, Linux, and Apple silicon Mac desktop, with a resizable main window and a system tray icon where supported.

## Stack

Rust owns microphone capture, transcription, global shortcuts, storage, and paste. The bundled HTML/CSS/JavaScript dashboard runs in WebView2 on Windows, WebKitGTK on Linux, and WKWebView on macOS.

## Users and purpose

People who dictate short bursts into desktop apps, including speakers who alternate between Bangla and English. Hold a shortcut, speak, and release on Windows, macOS, and Linux X11. Paste into the app in focus when the transcript is ready, with clipboard fallback. On Wayland, record from Home or with a start and stop shortcut held by GNOME, and paste the transcript yourself.

## Capabilities and constraints

Transcribe on the device with open-source models by default. Also support a separate OpenAI-compatible custom endpoint and, as an optional extra labelled unofficial, ChatGPT browser sign-in. Models are downloaded only when the user asks, and on-device audio never leaves the computer. Store the ChatGPT sign-in and custom keys in Windows Credential Manager, the macOS Keychain, or the Linux Secret Service keyring. Save transcript history and vocabulary locally. Recordings are kept on disk only when the user opts in; until a dictation is delivered, its audio waits on disk so a crash or failed transcription doesn't lose it. Dictionary hints may travel with the recording. Snippets are applied locally, and cleanup styles send text to the selected chat endpoint, or to ChatGPT through the existing sign-in when no endpoint is connected. Polish, which carries out spoken corrections, is opt-in. Use real local usage for dashboard metrics.

## Brand commitments

Hanasu takes its name from 話す, Japanese for “to speak.” The dashboard uses the palette and fonts in [DESIGN.md](DESIGN.md).
