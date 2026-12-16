# Hanasu desktop UI

Hanasu follows a Linear-style system: a near-black canvas, a ladder of slightly lighter surfaces, 1px hairline borders, one lavender-blue accent, and Inter for every piece of text. Dark is the default theme. Light is available in About, and System follows the OS.

## Tokens

All tokens live at the top of `ui/app.css`. The light theme redefines the same names.

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `--canvas` | `#08090A` | `#F4F5F8` | Sidebar |
| `--background` | `#0F1011` | `#FCFCFD` | Work area |
| `--surface` | `#141516` | `#FFFFFF` | Panels, lists, dialogs |
| `--surface-raised` | `#1C1D1F` | `#EEF0F3` | Current nav item, hover, icon tiles, keys |
| `--border` / `--border-strong` | `#23252A` / `#34343A` | `#E3E4E8` / `#CFD1D7` | Hairlines; strong for inputs and outline buttons |
| `--foreground` / `--secondary` | `#F7F8F8` / `#8A8F98` | `#1B1C1F` / `#60646C` | Text and secondary text |
| `--accent` | `#5E6AD2` | `#5E6AD2` | Primary buttons, switches, brand mark |
| `--accent-text` | `#8F99FF` | `#4E5AC4` | Links, focus rings, current nav icon, live waveform |

State colors appear only where they carry meaning: green for connected and ready, amber for missing setup, red for errors and deletion. There is no second decorative color, no gradient, and no drop shadow; depth comes from the surface ladder and hairlines.

## Type and shape

Inter (bundled, variable, `ui/fonts/inter.woff2`) carries headings, controls, and data. The base size is 14px. Page titles are 24px at weight 600 with -0.02em tracking; the dictation title is 28px. Numbers use tabular figures. Controls are 32px tall with 6px corners; panels use 12px corners.

## Layout

The shell keeps a fixed navigation rail and a scrollable work area. The rail lists the everyday pages. A profile button at its foot shows the account name and email beside an icon that carries the connection dot (green when ready, amber when setup needs attention, gray while checking) and opens a menu with the connection status, Settings, and About. Below 710 CSS pixels the rail collapses to icon buttons without removing destinations.

Home leads with the dictation panel: the shortcut as keycaps, the ChatGPT status, and the trial button. Its signature is the waveform mark on the right, which turns lavender-blue and the panel border lights up while recording. Below sit three usage numbers in one panel divided by hairlines, then recent dictations. Settings and About use the same grouped rows. Motion is limited to 150 to 250 ms state transitions.

## Outside the dashboard

The floating indicator is a near-black pill with a hairline border. While recording it shows cancel, 18 light bars that trace the last second of microphone level from right to left (dots in silence), a clock, and a light finish button; a held shortcut hides both buttons. Transcribing shows ten glowing bars, and success shows a green check. The pill eases between widths and respects reduced motion. The Windows version is drawn in `src/status.rs`; Linux uses `ui/pill.html`. The tray icon is the waveform on a lavender-blue disc, red while recording.

The Hanasu waveform mark is drawn in SVG in the interface and in Rust in the tray. `assets/hanasu.svg`, `assets/hanasu.png`, and `assets/hanasu.ico` (16 to 256 pixels) are rasterizations of the same five-bar mark in white on `#5E6AD2`.
