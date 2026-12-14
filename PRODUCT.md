# Hanasu

<!-- impeccable:product-schema 1 -->

## Platform

Windows and Linux desktop, with a resizable main window and a system tray icon where supported.

## Stack

Rust owns microphone capture, transcription, global shortcuts, storage, and paste. The bundled HTML/CSS/JavaScript dashboard runs in WebView2 on Windows and WebKitGTK on Linux.

## Users and purpose

People who dictate short bursts into desktop apps, including speakers who alternate between Bangla and English. Hold a shortcut, speak, and release on Windows and Linux X11. Paste into the app in focus when the transcript is ready, with clipboard fallback. On Wayland, record from Home and paste the transcript yourself.

## Capabilities and constraints

Support ChatGPT browser sign-in and a separate OpenAI-compatible custom endpoint. Store the ChatGPT sign-in and custom keys in Windows Credential Manager or the Linux Secret Service keyring. Save transcript history and vocabulary locally. Recordings are kept on disk only when the user opts in. Dictionary hints may travel with the recording. Snippets are applied locally, and cleanup styles send text to the selected chat endpoint. Use real local usage for dashboard metrics.

## Brand commitments

Hanasu takes its name from 話す, Japanese for “to speak.” The dashboard uses the palette and fonts in [DESIGN.md](DESIGN.md).
