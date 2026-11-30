# Hanasu

<!-- impeccable:product-schema 1 -->

## Platform

Windows and Linux desktop, with a resizable main window and a system tray icon where supported.

## Stack

Rust owns microphone capture, transcription, global shortcuts, storage, and paste. The bundled HTML/CSS/JavaScript dashboard runs in WebView2 on Windows and WebKitGTK on Linux.

## Users and purpose

People who dictate short bursts into desktop apps, including speakers who alternate between Bangla and English. Hold a shortcut, speak, and release on Windows and Linux X11. On Wayland, record from Home and paste the transcript yourself. Keep transcripts available to copy when the original window loses focus.

## Capabilities and constraints

Support Codex CLI with ChatGPT sign-in and a separate OpenAI-compatible custom endpoint. Store custom keys per URL in Windows Credential Manager or the Linux Secret Service keyring. Save transcript history and vocabulary locally; recording audio stays in memory until upload. Dictionary hints may travel with the recording. Snippets are applied locally, and cleanup styles send text to the configured custom endpoint. Use real local usage for dashboard metrics.

## Brand commitments

Hanasu takes its name from 話す, Japanese for “to speak.” The dashboard uses the palette and fonts in [DESIGN.md](DESIGN.md). [Handy](https://github.com/cjpais/Handy) inspired the layout and recovery controls.
