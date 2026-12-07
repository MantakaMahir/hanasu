# Hanasu — Open-source voice typing and Wispr Flow alternative

**Hanasu is a free, MIT-licensed voice typing app and Wispr Flow alternative for Windows and Linux.** Use push-to-talk dictation for messages, documents, editor chats, and AI prompts. Sign in with a compatible ChatGPT account through Codex, or bring your own OpenAI-compatible speech-to-text endpoint.

Hanasu has no subscription of its own. Provider costs, compatibility, and limits apply. The Codex integration is unofficial and uses an undocumented ChatGPT endpoint that may change.

[Website](https://mantakamahir.github.io/hanasu/) · [Setup and troubleshooting](https://mantakamahir.github.io/hanasu/docs/) · [GitHub releases](https://github.com/MantakaMahir/hanasu/releases)

![Hanasu on Windows: the Home dashboard shows the hold-to-talk shortcut, the Try dictation button, and the Ready to dictate checkmark.](docs/screenshots/home-windows.png)

## Download Hanasu

| Platform | Download | How to run |
| --- | --- | --- |
| Windows 10 / 11, x64 | **[Get it from Microsoft Store](https://apps.microsoft.com/detail/9MXHQFZ6VMS3)** · [Setup.exe](https://github.com/MantakaMahir/hanasu/releases/download/v0.4.6/Hanasu-Windows-x64-Setup.exe) · [Portable EXE](https://github.com/MantakaMahir/hanasu/releases/download/v0.4.6/Hanasu-Windows-x64.exe) | Install from the Store or run Setup, then open **Hanasu** from the Start menu. The portable version runs directly. |
| Ubuntu 24.04, x64 | [x64 DEB](https://github.com/MantakaMahir/hanasu/releases/download/v0.4.6/Hanasu-Linux-x64.deb) | `sudo apt install ./Hanasu-Linux-x64.deb` |
| Ubuntu 24.04, ARM64 | [ARM64 DEB](https://github.com/MantakaMahir/hanasu/releases/download/v0.4.6/Hanasu-Linux-arm64.deb) | `sudo apt install ./Hanasu-Linux-arm64.deb` |

The Microsoft Store package is free and signed. The direct Setup and portable EXEs are unsigned preview builds, so Windows may show a SmartScreen warning. Windows Setup installs for your user account and installs [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if it’s missing. The portable EXE needs WebView2 already installed. To uninstall, quit Hanasu from the tray and remove it in **Settings → Apps**.

Run the Linux install command from the folder where you saved the package, then open **Hanasu** from the applications menu. See the [v0.4.6 preview release](https://github.com/MantakaMahir/hanasu/releases/tag/v0.4.6) for checksums and [Releases](https://github.com/MantakaMahir/hanasu/releases) for other versions.

### Install and open with one paste

Paste the whole block for your system. If you are upgrading from an older release, quit Hanasu or the earlier Flow preview first.

**Windows x64**, in PowerShell (as your regular user):

```powershell
& {
    $ErrorActionPreference = 'Stop'
    $setup = Join-Path $env:TEMP "Hanasu-Setup-$([guid]::NewGuid()).exe"
    try {
        Invoke-WebRequest -UseBasicParsing 'https://github.com/MantakaMahir/hanasu/releases/download/v0.4.6/Hanasu-Windows-x64-Setup.exe' -OutFile $setup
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
    curl -fsSL "https://github.com/MantakaMahir/hanasu/releases/download/v0.4.6/Hanasu-Linux-$arch.deb" -o "$download/hanasu.deb"
    chmod 755 "$download"
    sudo apt install -y "$download/hanasu.deb"
    nohup hanasu-dictation >/dev/null 2>&1 &
)
```

### Update from inside Hanasu

Starting with v0.4.4, Hanasu checks for updates when it starts. Open **About → App updates** to check manually, turn automatic checks off, or install an available update and restart. Ubuntu asks for system authorization. If you are on v0.4.3 or earlier, install the current release using the instructions above. Your settings and history carry forward.

### X11 and Wayland support

| Desktop session | How to dictate | Where the text goes |
| --- | --- | --- |
| Windows or Linux X11 | In a text field, hold **Ctrl+Shift+F9**, speak, then release. In Settings, choose **Hold**, **Toggle**, or **Auto**, and change the shortcut or floating pill position. | Hanasu pastes into the app in focus when the transcript is ready. If paste is unavailable, the transcript goes to the clipboard. |
| Linux Wayland | On **Home**, select **Try dictation** and then **Stop recording**. | Hanasu copies the transcript. Paste it wherever you want. Global hold-to-talk, auto-paste, and the floating pill require X11 on Linux. |

From **Home**, **Try dictation** copies the transcript on both platforms. Each recording is limited to 60 seconds. Linux tray controls require desktop support for app indicators.

Hanasu supports auto-paste in editor and chat fields, including in VS Code and Cursor. Keep the intended field focused while transcription finishes. Recognized standalone terminals use the clipboard. If something else replaces the clipboard, you can recover the transcript from **History** when saving is enabled.

## Set up transcription

Hanasu offers two separate providers in **Setup**.

### Codex · ChatGPT account

1. Open Hanasu. It checks for Codex and your ChatGPT sign-in. If Codex is missing, select **Connect ChatGPT**. On Windows, Hanasu downloads and verifies the OpenAI helper in the app (about 114 MB). On Linux, Hanasu runs OpenAI’s user-level installer. Both use Codex `0.163.0`.
2. Finish signing in in your browser. Hanasu opens browser sign-in after setup if needed, or you can select **Sign in with ChatGPT** when prompted. If Hanasu finds an existing compatible session, it skips sign-in.
3. When Hanasu shows **Ready to dictate**, select **Try dictation** on Home and stop the recording to see and copy your transcript. If detection missed an existing install, enter the full Codex executable path in **Setup** and check again.

**Can I use ChatGPT Free?** Dictation worked in our test with a ChatGPT Free account. Hanasu has no subscription fee and this connection does not require a separate transcription API key. Account eligibility, workspace settings, and provider limits can vary. Use **Try dictation** to confirm your account works. The **Styles** tab can optionally connect a separate endpoint to edit the transcript after speech recognition.

This mode is an unofficial integration that relies on Codex account information and an undocumented ChatGPT voice endpoint. OpenAI can change which Codex versions and workspaces work with it. A verified sign-in confirms the Codex connection; the first dictation confirms transcription access. Hanasu starts no Codex agent session.

![Hanasu on Ubuntu: Setup shows the Codex provider and the Ready to dictate checkmark.](docs/screenshots/settings-linux.png)

### OpenAI-compatible endpoint

Choose **OpenAI-compatible endpoint** in Setup and save the full transcription URL (for example, `https://api.openai.com/v1/audio/transcriptions`), the model, and an API key if the server requires one. Use HTTPS, or HTTP for `localhost` or a loopback address. The server must accept a multipart WAV upload and return a JSON object with a `text` field.

A compatible server can run locally or be hosted elsewhere. This mode does not require a ChatGPT subscription; any charges come from the provider you choose.

## Styles, history, and updates

- **Styles:** Connect an OpenAI-compatible chat endpoint or reuse your custom transcription connection. Choose **Improve Transcriptions** or write a prompt of your own. Use it for regular dictation or with a dedicated shortcut. If cleanup fails, Hanasu keeps the original transcript.
- **History:** Search, copy, and star transcripts. Transcribe a local WAV file. To keep audio for playback and re-transcription, turn on **Save recordings** in **Settings → Advanced**.
- **About:** See the installed version, change the theme, and open the logs or app data. Hanasu shows **What’s new** on first launch after upgrading. You can turn this off in About.

## Features

- **Home and History:** Try the microphone, see recent dictations, and search, copy, or delete saved transcripts. You can turn off history for new dictations.
- **Dictionary:** Save names, acronyms, and phrases that your transcription provider often mishears. The app includes these hints with transcription requests.
- **Snippets:** Say a saved trigger by itself to insert a longer phrase, signature, or link. Expansion happens on your device.
- **Styles and Settings:** Choose how the transcript is handled, select a microphone, change the shortcut, or disable auto-paste and the floating indicator where available.

## Hanasu vs. Wispr Flow

**Choose Hanasu if you want free, open-source dictation on Windows or Ubuntu and control over where your audio goes.** Hanasu has no app subscription or weekly word cap. You can reuse a compatible ChatGPT account or choose your own speech-to-text provider. Wispr Flow is a better fit if you need mobile dictation, cross-device features, or meeting notes in the same product.

| What matters | Hanasu | Wispr Flow |
| --- | --- | --- |
| **Price and usage limits** | **Free app with no weekly word cap.** Provider limits or charges may apply. | Free plan with a [weekly dictation allowance](https://docs.wisprflow.ai/articles/3715544288-weekly-word-limit-not-resetting-troubleshooting-guide); [paid plans](https://wisprflow.ai/pricing) remove the weekly dictation cap. |
| **Source code** | **[MIT-licensed](LICENSE).** Inspect, modify, or build it yourself. | Proprietary app and managed service. |
| **Windows, Linux, and mobile** | Windows 10/11 x64 and **Ubuntu 24.04 x64/ARM64**. | [macOS, Windows, iPhone, and Android](https://docs.wisprflow.ai/articles/1036674442-supported-devices-and-system-requirements). Linux is not supported. |
| **Speech-to-text provider** | **Bring your own OpenAI-compatible endpoint**, or sign in with a compatible ChatGPT account through Codex. | Wispr Flow supplies and manages cloud transcription. |
| **ChatGPT Free** | Dictation worked in our test with ChatGPT Free, without a separate transcription API key. Compatibility may vary. | Uses a Wispr Flow account and plan. |
| **Offline dictation** | Use a separately configured local speech-to-text server. The public build does not include a speech model. | Dictation [always transcribes in the cloud](https://wisprflow.ai/data-controls). |
| **Where audio goes** | Directly to your selected provider. Hanasu does not run a transcription server. | Audio is processed in Wispr Flow’s cloud. [Storage and training controls](https://wisprflow.ai/data-controls) are available. |
| **Dictate into other apps** | Press and hold or toggle recording. Auto-paste on Windows and X11 where supported; on Wayland, record from Home and paste from the clipboard. | System-wide dictation on supported desktop and mobile devices. |
| **Dictionary and snippets** | Custom dictionary hints and snippets that expand locally. | Personal dictionary, automatic dictionary additions, and snippets; [shared tools](https://wisprflow.ai/features) on supported team plans. |
| **Formatting and cleanup** | **Choose your own cleanup model and prompts.** Run cleanup on regular dictation or with a separate shortcut. | Context-aware formatting and voice editing through [Command Mode](https://wisprflow.ai/data-controls). |
| **History and recordings** | Search, copy, star, or delete local transcripts. Saving recordings is optional. Import WAV files or re-transcribe saved recordings. | Dictation history with [storage controls](https://wisprflow.ai/privacy); Notetaker has separate retention settings. |
| **Meetings and team administration** | Focused on desktop dictation. No meeting notetaker or team admin console. | [Notetaker, shared workspaces, centralized billing, and administrative controls](https://wisprflow.ai/pricing), depending on plan and platform. |

Hanasu’s Codex integration is unofficial and uses an undocumented endpoint. See [ChatGPT setup and limits](https://mantakamahir.github.io/hanasu/chatgpt-dictation/) for how to test your account. For more alternatives, see the [comparison guide](https://mantakamahir.github.io/hanasu/compare/) covering Handy, OpenWhispr, and Voquill.

### Can I dictate into ChatGPT or Claude?

Yes. Focus the prompt field in ChatGPT or Claude and use the shortcut on Windows or Linux X11. On Wayland, record in Hanasu and paste into the prompt field. ChatGPT or Claude is the **destination** in this example; speech recognition still uses the provider selected in Hanasu.

The same workflow can be used to compose prompts for Claude Code, Codex, and Cursor. For standalone terminals, paste the transcript manually and review it before submitting.

### Do I need internet access?

Codex mode needs an internet connection. Hanasu does not bundle a speech model. To transcribe without internet access, connect it to an OpenAI-compatible transcription server running on your device.

## Where do my recordings and transcripts go?

Hanasu sends the recording and dictionary hints directly to ChatGPT’s transcription service or the endpoint you configured. It keeps audio in memory unless you opt in to saving it locally. If you enable cleanup, the selected chat endpoint receives the transcript as text. History, dictionary entries, snippets, and prompts are stored on your device. There is no Hanasu transcription server. The app does not store a copy of your Codex token; custom API keys are saved per URL in Windows Credential Manager or the Linux desktop keyring (Secret Service).

**Upgrading from the Flow preview:** Quit Flow first. Hanasu uses the same Windows settings, history, and saved credentials. On Linux it keeps the same configuration, library, and keyring entries; installing the new `.deb` with `apt` replaces the old `flow-dictation` package if present.

## Build from source

Use stable Rust. On Windows, run `cargo build --locked --release` from an x64 Visual Studio Developer PowerShell with the C++ Build Tools and Windows SDK installed. The executable is `target/release/hanasu-dictation.exe`. Run `./scripts/package-windows.ps1` to build Setup and the portable download under `target/packages/`.

On Ubuntu 24.04, install the build dependencies and package the binary:

```sh
sudo apt install build-essential pkg-config dpkg-dev libgtk-3-dev libwebkit2gtk-4.1-dev \
  libayatana-appindicator3-dev libasound2-dev libpulse-dev libssl-dev libdbus-1-dev
cargo build --locked --release
bash scripts/package-linux.sh
```

The package is written to `target/packages/`. The dashboard is bundled with the app. Rust handles microphone capture, transcription, local storage, global shortcuts, and paste.

## Contribute

Report reproducible issues on [GitHub Issues](https://github.com/MantakaMahir/hanasu/issues). Include your Hanasu version, OS, Linux session type if applicable, and steps to reproduce. Omit API keys and private transcripts. For code changes, build locally and run `cargo test --locked` before opening a pull request.

## License

Hanasu is released under the [MIT License](LICENSE).
