# Hanasu — Open-source voice typing and Wispr Flow alternative

**Hanasu is a free, MIT-licensed voice typing app and Wispr Flow alternative for Mac, Windows, and Linux.** Use push-to-talk dictation for messages, documents, editor chats, and AI prompts. Speech becomes text on your own computer with an open-source model, with no account and no internet connection needed. You can also bring your own OpenAI-compatible speech-to-text endpoint.

The app is free, including at work, with no subscription. Provider costs, compatibility, and limits apply. Signing in with ChatGPT is an optional, unofficial extra. Hanasu isn’t affiliated with OpenAI, and that sign-in may stop working at any time.

[Website](https://hanasu.gotiq.co/) · [Hanasu for Business](https://hanasu.gotiq.co/pricing/#business) · [Setup and troubleshooting](https://hanasu.gotiq.co/docs/) · [GitHub releases](https://github.com/MantakaMahir/hanasu/releases)

![Animated demo: hold Ctrl+Shift+F9, speak, and let go. The words appear in a message, then in a code editor. Speech models can also run offline on your own computer, and meetings get summaries without a bot.](docs/demo.gif)

## Download Hanasu

| Platform | Download | How to run |
| --- | --- | --- |
| Windows 10 / 11, x64 | **[Get it from Microsoft Store](https://apps.microsoft.com/detail/9MXHQFZ6VMS3)** · [Setup.exe](https://github.com/MantakaMahir/hanasu/releases/download/v0.8.1/Hanasu-Windows-x64-Setup.exe) · [Portable EXE](https://github.com/MantakaMahir/hanasu/releases/download/v0.8.1/Hanasu-Windows-x64.exe) | Install from the Store or run Setup, then open **Hanasu** from the Start menu. The portable version runs directly. |
| Mac with Apple silicon (M1 or newer), macOS 13 or later | [DMG](https://github.com/MantakaMahir/hanasu/releases/download/v0.8.1/Hanasu-macOS-arm64.dmg) | Drag **Hanasu** to Applications, then follow [Open Hanasu on a Mac](#open-hanasu-on-a-mac). Intel Macs aren’t supported. |
| Ubuntu 24.04, x64 | [x64 DEB](https://github.com/MantakaMahir/hanasu/releases/download/v0.8.1/Hanasu-Linux-x64.deb) | `sudo apt install ./Hanasu-Linux-x64.deb` |
| Ubuntu 24.04, ARM64 | [ARM64 DEB](https://github.com/MantakaMahir/hanasu/releases/download/v0.8.1/Hanasu-Linux-arm64.deb) | `sudo apt install ./Hanasu-Linux-arm64.deb` |

The Microsoft Store package is free and signed. The direct Setup and portable EXEs are unsigned preview builds, so Windows may show a SmartScreen warning. Windows Setup installs for your user account and installs [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if it’s missing. The portable EXE needs WebView2 already installed. Installed copies start with your computer, quietly in the background; change that under **Launch at login** in Hanasu’s Settings. To uninstall, quit Hanasu from the tray and remove it in **Settings → Apps**.

Run the Linux install command from the folder where you saved the package, then open **Hanasu** from the applications menu. See the [v0.8.1 preview release](https://github.com/MantakaMahir/hanasu/releases/tag/v0.8.1) for checksums and [Releases](https://github.com/MantakaMahir/hanasu/releases) for other versions.

### Open Hanasu on a Mac

The Mac app isn’t verified by Apple yet, so macOS blocks it the first time.

1. Open Hanasu. When macOS blocks it, go to **System Settings → Privacy & Security**, scroll down, and select **Open Anyway**.
2. When macOS asks, allow **Accessibility** so Hanasu can paste for you. Then quit and reopen Hanasu.
3. On **Home**, select **Download** to get a speech model.
4. Click into a text field, hold **Ctrl+Shift+Space**, speak, and let go. Allow the microphone the first time.

On a Mac, the recording pill has no buttons.

### Install and open with one paste

Paste the whole block for your system. If you are upgrading from an older release, quit Hanasu or the earlier Flow preview first.

**Windows x64**, in PowerShell (as your regular user):

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $setup = Join-Path $env:TEMP "Hanasu-Setup-$([guid]::NewGuid()).exe"
    try {
        Invoke-WebRequest -UseBasicParsing 'https://github.com/MantakaMahir/hanasu/releases/download/v0.8.1/Hanasu-Windows-x64-Setup.exe' -OutFile $setup
        $result = Start-Process $setup -ArgumentList '/SILENT /NORESTART' -Wait -PassThru
        if ($result.ExitCode -ne 0) { throw "Hanasu Setup exited with code $($result.ExitCode)." }
        Start-Process (Join-Path ([Environment]::GetFolderPath('Programs')) 'Hanasu.lnk')
    } finally {
        Remove-Item -LiteralPath $setup -ErrorAction SilentlyContinue
    }
}
```

**Ubuntu 24.04**, in a terminal in your desktop session (selects x64 or ARM64 automatically):

```bash
(
    set -e
    case "$(dpkg --print-architecture)" in
        amd64) arch=x64 ;;
        arm64) arch=arm64 ;;
        *) printf '%s\n' 'Hanasu supports Ubuntu 24.04 on x64 and ARM64.' >&2; exit 1 ;;
    esac
    command -v curl >/dev/null || sudo apt install -y curl
    download=$(mktemp -d)
    trap 'rm -f "$download/hanasu.deb"; rmdir "$download"' EXIT
    curl -fsSL "https://github.com/MantakaMahir/hanasu/releases/download/v0.8.1/Hanasu-Linux-$arch.deb" -o "$download/hanasu.deb"
    chmod 755 "$download"
    sudo apt install -y "$download/hanasu.deb"
    nohup hanasu-dictation >/dev/null 2>&1 &
)
```

### Update from inside Hanasu

Hanasu checks for updates when it starts and every six hours. When a new version is out, a popup offers to install it and restart, and you can skip that version. Open **About → App updates** to check manually or turn automatic checks off. Ubuntu asks for system authorization. Versions before v0.8.1 show a short note instead of the popup, and you install from About. If you are on v0.4.3 or earlier, install the current release using the instructions above. Your settings and history carry forward. On a Mac, the popup downloads the new DMG in your browser, and you replace the app yourself.

### Mac, X11, and Wayland support

| Desktop session | How to dictate | Where the text goes |
| --- | --- | --- |
| Windows or Linux X11 | In a text field, hold **Ctrl+Win** on Windows or **Ctrl+Shift+F9** on Linux, speak, then release. In Settings, choose **Hold**, **Toggle**, or **Auto**, and change the shortcut or floating pill position. | Hanasu pastes into the app in focus when the transcript is ready. If paste is unavailable, the transcript goes to the clipboard. |
| Mac | In a text field, hold **Ctrl+Shift+Space**, speak, then release. | Hanasu pastes into the app in focus once you allow **Accessibility**. Otherwise, the transcript goes to the clipboard. |
| Linux Wayland | On **Home**, select **Try dictation** and then **Stop recording**. On GNOME, set a **Start and stop shortcut** in Settings to start and stop recording from any app. | Hanasu copies the transcript. Paste it wherever you want. The floating pill appears through XWayland when it is available. Hold-to-talk and auto-paste require X11 on Linux. |

From **Home**, **Try dictation** copies the transcript on every platform. Each recording is limited to 30 minutes, and the pill counts down the last ten seconds in red. Linux tray controls require desktop support for app indicators.

Hanasu supports auto-paste in editor and chat fields, including in VS Code and Cursor. Keep the intended field focused while transcription finishes. Terminals such as Windows Terminal, GNOME Terminal, and iTerm2 get the text on one line, and nothing runs until you press Enter. Turn that off under **Styles → Pasting → Paste into terminals** to only copy it. A few terminals, such as xterm, always use the clipboard. If something else replaces the clipboard, you can recover the transcript from **History** when saving is enabled.

## Set up transcription

Hanasu offers three separate providers, as tabs in **Settings → Transcription**.

### On-device model (private, offline)

This is how Hanasu works out of the box.

1. Open Hanasu, choose **On this computer**, and select **Download**. The first download is about 40 MB.
2. Dictate. [TinyASR](https://github.com/dkaraush/tinyasr) hears which of 73 languages you speak. Each language downloads the first time you use it, about 35 MB, and works without an internet connection from then on.
3. To try another model, open **Settings → Transcription**. Each row shows its size, languages, and license. For English and nine other widely spoken languages, the larger model marked **More accurate** makes fewer mistakes than TinyASR.

Hanasu tells languages apart best when it knows which ones to expect, so choose yours under **Preferred languages** in Settings. That matters most for short phrases, and for Kurdish, Kyrgyz, Burmese, Odia, and Punjabi, which it often takes for another language.

The list has 79 open-source speech models: TinyASR, and 78 from the [Handy](https://github.com/cjpais/Handy) catalog, including Whisper, Parakeet, Canary, Moonshine, and Voxtral, and run through [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp). Larger models are slower. On x64, your processor needs AVX2 (most PCs since about 2013).

Models are stored in the shared Hugging Face cache (`~/.cache/huggingface/hub`). Hanasu can use a catalog model that Handy already downloaded, and deleting it in Hanasu removes it for Handy too.

![Hanasu on Ubuntu: Settings shows the offline speech model in use, a more accurate one to download, and 77 more.](docs/screenshots/settings-linux.png)

### OpenAI-compatible endpoint

Choose **OpenAI-compatible endpoint** in Setup and save the full transcription URL (for example, `https://api.openai.com/v1/audio/transcriptions`), the model, and an API key if the server requires one. Use HTTPS, or HTTP for `localhost` or a loopback address. The server must accept a multipart WAV upload and return a JSON object with a `text` field.

A compatible server can run locally or be hosted elsewhere. This mode does not require a ChatGPT subscription; any charges come from the provider you choose.

### ChatGPT account (optional, unofficial)

1. In **Settings → Transcription**, choose **ChatGPT (unofficial)** and select **Sign in with ChatGPT**. There is nothing else to install.
2. Finish signing in in your browser, then return to Hanasu. If Hanasu already has a saved sign-in, it skips this step. If another app is using the sign-in ports, Hanasu shows a code to enter on the page instead.
3. When Hanasu shows **Ready to dictate**, select **Try dictation** on Home and stop the recording to see and copy your transcript.

**Can I use ChatGPT Free?** Dictation worked in our test with a ChatGPT Free account. Hanasu has no subscription fee and this connection does not require a separate transcription API key. Account eligibility, workspace settings, and provider limits can vary. Use **Try dictation** to confirm your account works. The **Styles** tab can optionally connect a separate endpoint to edit the transcript after speech recognition.

This mode is an unofficial integration. It isn’t made, approved, or supported by OpenAI, and it can stop working at any time. Hanasu signs in with the same browser flow as OpenAI’s Codex CLI, so the consent page names Codex, and it calls an undocumented ChatGPT voice endpoint. OpenAI can change which accounts and workspaces work with it. A verified sign-in confirms the connection; the first dictation confirms transcription access. Hanasu starts no agent session.

## Styles, history, and updates

- **Styles:** Connect an OpenAI-compatible chat endpoint or reuse your custom transcription connection. Choose **Polish**, which carries out spoken corrections such as “scratch that,” **Improve Transcriptions**, or a prompt of your own. You can also clean up with your ChatGPT sign-in (unofficial), whatever does the transcribing: choose it under **Styles → Cleanup model**. Use it for regular dictation or with a dedicated shortcut. If cleanup fails, Hanasu keeps the original transcript.
- **History:** Search, copy, and star transcripts. To keep audio for playback and re-transcription, turn on **Save recordings** in **Settings → Advanced**.
- **About:** See the installed version, change the theme, and open the logs or app data. Hanasu shows **What’s new** on first launch after upgrading. You can turn this off in About.

## Features

![Hanasu on Windows: the Home dashboard shows the hold-to-talk shortcut, the Try dictation button, and the Ready to dictate checkmark.](docs/screenshots/home-windows.png)

- **Home and History:** Try the microphone and watch a small waveform follow your voice, see recent dictations, and search, copy, or delete saved transcripts. You can turn off history for new dictations.
- **Dictionary:** Save names, acronyms, and phrases that your transcription provider often mishears. The app includes these hints with transcription requests. Star the words that matter most and sort by how often you use them.
- **Learns from your corrections:** Edit a transcript in History and Hanasu suggests the words you changed. Add one to your dictionary or always fix it with a replacement rule, such as “hana sue” to “Hanasu.” Nothing is added until you choose it, and rules run on your device.
- **Audio and video files:** Transcribe MP3, M4A, WAV, FLAC, OGG, and Opus files, or the sound from MP4, MOV, MKV, and WebM videos. Choose them on History or drop them on the window; several files wait in a queue. Long recordings (hours) are sent in short parts split at pauses, with progress and a Cancel button. Each transcript has a timestamp per part and goes to History. Export it as text, Markdown, or SRT subtitles.
- **Snippets:** Say a saved trigger by itself to insert a longer phrase, signature, or link, or let it expand inside a sentence. Write snippets in Markdown to paste bold, italic, links, and lists into apps that accept formatting, with plain text everywhere else. Expansion happens on your device.
- **Stats:** See your day streak, words dictated, words per minute, estimated time saved, and which apps you dictate into. Stats stay on your device, app names are kept only while history is on, and you can clear them at any time.
- **Quick language switch:** With more than one preferred language, pick the one you are about to speak from Home or the tray menu.
- **Import and export:** Back up your dictionary, replacements, and snippets as a JSON file, or import JSON, CSV, or plain-text word lists from another app.
- **Styles and Settings:** Choose how the transcript is handled, select a microphone, change the shortcut, or disable auto-paste and the floating indicator where available.
- **Long dictation:** Record for up to 30 minutes, or transcribe a WAV file of the same length. Hanasu splits long audio at pauses, transcribes the pieces in order, and joins the text.
- **Hands-free:** Double-tap the dictation shortcut to keep recording without holding it. Press the shortcut again to finish.
- **Mouse button:** On Windows and Linux X11, choose the middle, back, or forward mouse button in Settings to start dictation.
- **Nothing lost:** If Hanasu quits or a transcription fails, the recording waits under Unfinished dictations in History, so you can transcribe it again.
- **Microphone help:** Hanasu falls back to the system default when the chosen microphone is unplugged, warns when it hears only silence, and raises whispered speech to a normal level before transcribing it.
- **Polish:** An opt-in style that carries out spoken corrections such as “scratch that” or “no wait, six,” removes filler words, and puts spoken lists on separate lines. It runs through your ChatGPT sign-in or a connected cleanup endpoint.
- **Edit by voice:** Select text in any app, hold the edit shortcut, and say what to change, such as “make this shorter.” Hanasu replaces the selection. With nothing selected, say what to write and Hanasu types it. A quick edit shortcut applies **Polish**, **Shorter**, **Fix grammar**, or one of your own prompts without speaking. Set the shortcuts in **Styles**.
- **Assistant:** Hold the assistant shortcut and ask a question. The answer appears on Home and is copied to the clipboard, never typed into the app.
- **Context, code, and languages:** Optionally let cleanup see the app name, window title, and selected text so names are spelled right (off by default; password fields are never read). In code editors and terminals, cleanup keeps identifiers and turns “camel case user name” into `userName`. Spoken file names such as “main dot rs” become `main.rs` on every dictation. **Write in** delivers your dictation in another language. A style can also target a website by words in its window title, such as Gmail.
- **Your own modes (Hanasu Pro):** Make up to ten modes in **Styles**, each with its own shortcut, instructions, and output language. One writes an email, another turns your words into a prompt or translates them to English. Modes need a cleanup model, and shortcuts for them aren’t available on Wayland.
- **Offline cleanup:** In **Styles**, choose **This computer** under **Cleanup model** and download one of four Qwen3 text models (0.6 GB to 5 GB, Apache 2.0). Hanasu recommends one for your computer's memory. The **Clean** prompt removes fillers, applies self-corrections ("at 2, actually 3" becomes "at 3"), fixes punctuation, and turns spoken lists into lists, at a **Light**, **Standard**, or **Thorough** strength. Your own prompts work with it too. If the model fails, takes too long, or returns something far off in length, Hanasu keeps the original transcript.
- **Meetings:** Record a call or a conversation for up to three hours, with no bot joining the call. Hanasu records your microphone as “You” and the computer’s sound as “Others” (on macOS 14.6 or later; microphone only on older macOS) and transcribes as you talk.
  - **Recording:** Start from any app with a shortcut, pause, record more later, or upload an audio or video file. Your computer stays awake while it records. On Windows, Hanasu notices calls in Zoom, Teams, Meet, and other apps, offers to record, and stops after the call.
  - **Transcript:** Hanasu takes the other side’s echo out of your microphone and drops lines the speech model makes up in silence. An optional on-device model tells up to four people apart, on a call or around one microphone. On Windows, names come from the Zoom, Teams, or Meet window when it shows who is talking. You can find words, rename speakers, play a line, and transcribe again with another model.
  - **Summary and notes:** When you stop, Hanasu writes a summary by topic with next steps and gives the meeting a title. Notes you type during the meeting guide it. Edit the summary, copy it, or ask for it again in another way. If you transcribe on your computer but your cleanup model runs online, Hanasu waits for you to ask for the summary.
  - **Ask:** Ask about one meeting, a folder, a day, a week, or everything. Answers link to the moment they come from, and chats stay on this computer.
  - **Organizing:** Folders with colors and icons, search, a trash that keeps meetings for 30 days, and export to Markdown, text, or SRT.
  - Summaries and answers use the cleanup model from Styles. You can let Claude Desktop and other MCP apps read your meetings through `hanasu-dictation mcp`; this is off by default and read-only.
- **Sync between your computers:** In Settings → Sync, choose a folder you already sync (Dropbox, OneDrive, iCloud Drive, Syncthing, or a network share). Hanasu keeps your dictionary, snippets, prompts, and app styles the same on every computer that uses the folder, and optionally your preferences and history. Each computer writes its own file, changes are merged item by item, and a passphrase can encrypt everything Hanasu writes there (XChaCha20-Poly1305 with an Argon2id key). API keys, sign-ins, and license keys are never synced. No account or server is involved.
- **Team dictionary:** In Settings → Team dictionary, choose a folder your team shares. Its words and snippets appear read-only in Dictionary and Snippets, labelled Team, and anyone who can add files to the folder can publish their own entries to it.
- **Words while you speak:** With an on-device model, turn on Settings → Show words while you speak to see a rough transcript in the floating indicator and on Home as you talk. The final transcript still replaces it and is the only text pasted. Models that can't stop a preview early don't show one, so the final transcript is never delayed.

Edit by voice, the assistant, and meeting summaries send text to the cleanup model you set up in **Styles**. Hanasu never runs them on a server of its own.

## Hanasu vs. Wispr Flow

**Choose Hanasu if you want free, open-source dictation on Mac, Windows, or Ubuntu and control over where your audio goes.** Hanasu has no app subscription or weekly word cap. You can reuse a compatible ChatGPT account or choose your own speech-to-text provider. Wispr Flow is a better fit if you need mobile dictation or centrally managed accounts.

| What matters | Hanasu | Wispr Flow |
| --- | --- | --- |
| **Price and usage limits** | **Free app with no weekly word cap.** Provider limits or charges may apply. | Free plan with a [weekly dictation allowance](https://docs.wisprflow.ai/articles/3715544288-weekly-word-limit-not-resetting-troubleshooting-guide); [paid plans](https://wisprflow.ai/pricing) remove the weekly dictation cap. |
| **Source code** | **[MIT-licensed](LICENSE).** Inspect, modify, or build it yourself. | Proprietary app and managed service. |
| **Mac, Windows, Linux, and mobile** | Macs with Apple silicon, Windows 10/11 x64, and **Ubuntu 24.04 x64/ARM64**. | [macOS, Windows, Linux (x86_64 only), iPhone, and Android](https://docs.wisprflow.ai/articles/1036674442-supported-devices-and-system-requirements). |
| **Speech-to-text provider** | **Run an open-source model on your computer**, bring your own OpenAI-compatible endpoint, or sign in with a compatible ChatGPT account (unofficial). | Wispr Flow supplies and manages cloud transcription. |
| **ChatGPT Free** | Dictation worked in our test with ChatGPT Free, without a separate transcription API key. Compatibility may vary. | Uses a Wispr Flow account and plan. |
| **Offline dictation** | Download an [on-device model](#on-device-model-private-offline) in Setup, or use your own local speech-to-text server. | Dictation [always transcribes in the cloud](https://wisprflow.ai/data-controls). |
| **Where audio goes** | Nowhere with an on-device model; otherwise directly to your selected provider. Hanasu does not run a transcription server. | Audio is processed in Wispr Flow’s cloud. [Storage and training controls](https://wisprflow.ai/data-controls) are available. |
| **Dictate into other apps** | Press and hold or toggle recording. Auto-paste on Mac, Windows, and X11 where supported; on Wayland, record from Home and paste from the clipboard. | System-wide dictation on supported desktop and mobile devices. |
| **Dictionary and snippets** | Dictionary hints, replacement rules learned from your corrections, and snippets that expand locally, inside sentences, or with formatting. Import and export as JSON or CSV, sync them between your computers, or share them with a team, all through a folder you choose. | Personal dictionary, automatic dictionary additions, and snippets; [shared tools](https://wisprflow.ai/features) on supported team plans. |
| **Formatting and cleanup** | **Choose your own cleanup model and prompts**, including a model that runs offline. Edit selected text by voice, ask an assistant, translate as you speak, and set a style for each app. | Context-aware formatting and voice editing through [Command Mode](https://wisprflow.ai/data-controls). |
| **History and recordings** | Search, copy, star, or delete local transcripts. Saving recordings is optional. Transcribe audio and video files or re-transcribe saved recordings. | Dictation history with [storage controls](https://wisprflow.ai/privacy); Notetaker has separate retention settings. |
| **Meetings and team administration** | Private meeting notes recorded on your computer, with no bot joining the call, plus summaries from the model you choose. A shared team dictionary, but no admin console. | [Notetaker, shared workspaces, centralized billing, and administrative controls](https://wisprflow.ai/pricing), depending on plan and platform. |

Hanasu’s ChatGPT integration is unofficial and uses an undocumented endpoint. See [ChatGPT setup and limits](https://hanasu.gotiq.co/chatgpt-dictation/) for how to test your account. For more alternatives, see the [comparison guide](https://hanasu.gotiq.co/compare/) covering Handy, OpenWhispr, and Voquill.

### Can I dictate into ChatGPT or Claude?

Yes. Focus the prompt field in ChatGPT or Claude and use the shortcut on Mac, Windows, or Linux X11. On Wayland, record in Hanasu and paste into the prompt field. ChatGPT or Claude is the **destination** in this example; speech recognition still uses the provider selected in Hanasu.

The same workflow can be used to compose prompts for Claude Code, Codex, and Cursor. Hanasu also pastes into the terminal they run in, on one line, so you can review it before you press Enter.

### Do I need internet access?

ChatGPT mode does. To transcribe offline, download an [on-device model](#on-device-model-private-offline) once, or connect an OpenAI-compatible transcription server running on your device.

## Where do my recordings and transcripts go?

With an on-device model, recordings and dictionary hints stay on your computer. Otherwise, Hanasu sends them directly to ChatGPT’s transcription service or the endpoint you configured. While you dictate, it writes the audio to its local data folder and deletes it once the text is pasted, copied, or saved in History; audio from an interrupted or failed dictation stays there until you transcribe or delete it. New installs keep recordings with your history; you can turn that off in Settings. If you enable cleanup, the selected chat endpoint, or ChatGPT when you choose it for cleanup or transcribe with it and set no other model, receives the transcript as text. With a cleanup model on this computer, the text stays on your device. History, dictionary entries, snippets, and prompts are stored on your device. There is no Hanasu transcription server. Your ChatGPT sign-in and custom API keys are saved in Windows Credential Manager or the Linux desktop keyring (Secret Service). Signing out in Setup removes the saved sign-in.

**Upgrading from the Flow preview:** Quit Flow first. Hanasu uses the same Windows settings, history, and saved credentials. On Linux it keeps the same configuration, library, and keyring entries; installing the new `.deb` with `apt` replaces the old `flow-dictation` package if present.

## Hanasu Pro

Hanasu is free, with no word or time limit. [Hanasu Pro](https://hanasu.gotiq.co/pricing/) costs $29 once and adds your own modes, a style for each app, meeting summary templates, and saving meetings to a folder. Try it free for 14 days from **Hanasu Pro** in the sidebar, with no card. When the trial ends, what you set up is kept and the free features keep working.

## Hanasu for Business

[Hanasu for Business](https://hanasu.gotiq.co/pricing/#business) costs $39 per person per year. It adds a commercial license on record, an invoice, priority email support, and written help setting up on-device-only dictation. It uses the same open-source app, and buying it helps fund development.

## Build from source

Use stable Rust. On Windows, run `cargo build --locked --release` from an x64 Visual Studio Developer PowerShell with the C++ Build Tools, CMake, and Windows SDK installed. The executable is `target/release/hanasu-dictation.exe`. Run `./scripts/package-windows.ps1` to build Setup and the portable download under `target/packages/`.

On Ubuntu 24.04, install the build dependencies and package the binary:

```sh
sudo apt install build-essential cmake pkg-config dpkg-dev libgtk-3-dev libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev libasound2-dev libpulse-dev libssl-dev libdbus-1-dev
cargo build --locked --release
bash scripts/package-linux.sh
```

On an Apple silicon Mac, install the Xcode command line tools and CMake, then run `cargo build --locked --release` and `bash scripts/package-macos.sh` to build the DMG.

The package is written to `target/packages/`. The dashboard is bundled with the app. Rust handles microphone capture, transcription, local storage, global shortcuts, and paste.

## Contribute

Report reproducible issues on [GitHub Issues](https://github.com/MantakaMahir/hanasu/issues). Include your Hanasu version, OS, Linux session type if applicable, and steps to reproduce. Omit API keys and private transcripts. For code changes, build locally and run `cargo test --locked` before opening a pull request.

## License

Hanasu is released under the [MIT License](LICENSE).
