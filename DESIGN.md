# Hanasu desktop UI

The dashboard uses the supplied cream, forest, ink, warm white, lavender, stone, ash, and orange tokens in `ui/app.css`. Forest owns the main action and the dictation banner. Lavender highlights the recording action and speed metric. Orange signals the microphone and time estimate. Ash is reserved for low-emphasis indicators; small secondary copy uses a darker tone for contrast.

EB Garamond is used for headings and the wordmark. Figtree is used for controls and body text, with a Windows fallback for Bangla and other uncovered scripts. Both primary fonts are bundled. The shell keeps a fixed navigation rail and a scrollable work area. Below 710 CSS pixels, the rail collapses to named icon buttons without removing destinations.

Home leads with the actual shortcut and a microphone trial, followed by three real history measures and recent text. Table-like lists and grouped forms share the same border, fill, and focus treatment. Confirmation dialogs protect deletion. The floating indicator is an ink-colored pill with a live input meter and status text. On Windows and Linux X11 it stays outside the keyboard focus chain. On Wayland, Home shows the recording status.

Home shows the next Codex setup action in place of the recorder until sign-in is verified, then pairs a checkmark with the live dictation control. Settings puts the transcription provider first and reveals only its relevant fields. The sidebar reports the saved provider and its setup state, while the form marks unsaved changes and shows sign-in errors next to the controls.

The Hanasu waveform mark is drawn in SVG in the interface and in Rust in the tray. `assets/hanasu.ico` is an original rasterization of the same five-bar motif for the Windows executable, with 16, 32, 48, and 64 pixel variants.
