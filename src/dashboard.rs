use crate::library::{Snippet, Style};
#[cfg(windows)]
use crate::settings::wide;
use crate::settings::{AdvancedOptions, DictationOptions, Theme};
#[cfg(windows)]
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use serde::Deserialize;
use std::borrow::Cow;
#[cfg(windows)]
use std::num::NonZeroIsize;
use std::path::Path;
#[cfg(windows)]
use std::ptr::{null, null_mut};
#[cfg(not(windows))]
use tao::event_loop::EventLoopWindowTarget;
#[cfg(not(windows))]
use tao::window::Window;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
#[cfg(windows)]
use windows_sys::Win32::Graphics::Gdi::CreateSolidBrush;
#[cfg(windows)]
use windows_sys::Win32::UI::Shell::ShellExecuteW;
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging::*;
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;
use wry::http::{Request, Response, StatusCode};
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};
use zeroize::Zeroizing;

#[cfg(windows)]
const ORIGIN: &str = "https://hanasu.localhost/";
#[cfg(not(windows))]
const ORIGIN: &str = LOCAL_URL;
const LOCAL_URL: &str = "hanasu://localhost/";
const TITLE: &str = "Hanasu";
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Ready,
    CaptureShortcut {
        active: bool,
    },
    RefreshMicrophones,
    SaveProvider {
        update: ProviderUpdate,
        #[serde(default)]
        key: String,
    },
    CheckChatgpt,
    SignInChatgpt,
    LogoutChatgpt,
    CancelChatgptSignIn,
    DownloadModel {
        id: String,
    },
    CancelModelDownload,
    DeleteModel {
        id: String,
    },
    SaveSettings {
        shortcut: String,
        auto_paste: bool,
        save_history: bool,
        save_recordings: bool,
        microphone: Option<String>,
        show_overlay: bool,
        start_hidden: bool,
        dictation: DictationOptions,
        advanced: AdvancedOptions,
    },
    SaveAppearance {
        theme: Theme,
        show_whats_new: bool,
    },
    DismissUpdate,
    CheckForUpdates,
    InstallUpdate,
    SetAutomaticUpdateChecks {
        enabled: bool,
    },
    OpenSource,
    OpenReleases,
    OpenLicense,
    OpenIssues,
    OpenAppData,
    OpenLogs,
    PreviewSound {
        output_device: Option<String>,
        volume: u8,
    },
    SaveCleanup {
        base_url: String,
        model: String,
        #[serde(default)]
        key: String,
        use_transcription_endpoint: bool,
    },
    RemoveCleanupKey,
    SaveCleanupShortcut {
        shortcut: String,
        apply_to_regular: bool,
    },
    SavePrompt {
        id: Option<u32>,
        label: String,
        instructions: String,
    },
    DeletePrompt {
        id: u32,
    },
    SelectPrompt {
        style: Style,
        custom_id: Option<u32>,
    },
    /// Asks for the apps that have a window open, to choose one for an app style.
    ListApps,
    SaveAppStyle {
        app: String,
        style: Style,
        custom_id: Option<u32>,
    },
    DeleteAppStyle {
        app: String,
    },
    ActivateLicense {
        key: String,
    },
    RemoveLicense,
    OpenPro,
    RemoveKey {
        endpoint: String,
    },
    Copy {
        id: u64,
    },
    ReadEntry {
        id: u64,
    },
    SearchHistory {
        query: String,
    },
    DeleteEntry {
        id: u64,
    },
    FavoriteEntry {
        id: u64,
    },
    OpenRecordings,
    TranscribeFile,
    Retranscribe {
        id: u64,
    },
    PlayRecording {
        id: u64,
    },
    SeekRecording {
        id: u64,
        elapsed_ms: u64,
    },
    ClearHistory,
    AddWord {
        word: String,
    },
    RemoveWord {
        word: String,
    },
    SaveSnippet {
        previous: Option<String>,
        snippet: Snippet,
    },
    DeleteSnippet {
        trigger: String,
    },
    /// Saves a corrected transcript and answers with words to learn from it.
    EditEntry {
        id: u64,
        text: String,
    },
    StarWord {
        word: String,
    },
    SaveReplacement {
        previous: Option<String>,
        from: String,
        to: String,
    },
    DeleteReplacement {
        from: String,
    },
    /// Picks one preferred language for the next dictations, or None for all.
    SetLanguage {
        code: Option<String>,
    },
    /// The page's time zone, so stats count days on the user's calendar.
    SetTimeZone {
        offset_minutes: i32,
    },
    ClearStats,
    ExportWords,
    ImportWords,
    ToggleRecording,
    CancelRecording,
    /// The page draws its own title bar on Windows.
    Window {
        action: WindowAction,
    },
    Quit,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowAction {
    Drag,
    ResizeTop,
    Minimize,
    ToggleMaximize,
    Close,
}

#[derive(Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum ProviderUpdate {
    Custom {
        url: String,
        model: String,
        #[serde(default)]
        cleanup_model: String,
    },
    #[serde(rename = "chatgpt")]
    ChatGpt,
    Local {
        model: String,
    },
}

pub struct Dashboard {
    webview: WebView,
    _context: WebContext,
    #[cfg(windows)]
    window: DashboardWindow,
    #[cfg(not(windows))]
    window: Window,
}

impl Dashboard {
    #[cfg(windows)]
    pub fn new(
        instance: HINSTANCE,
        data: &Path,
        on_command: impl Fn(Command) + 'static,
    ) -> Result<Self, &'static str> {
        let window = DashboardWindow::new(instance)?;
        let mut context = WebContext::new(Some(data.join("WebView2")));
        let webview = dashboard_view(&mut context, on_command)
            .with_https_scheme(true)
            .with_browser_accelerator_keys(false)
            .build(&window)
            .map_err(|_| "Hanasu couldn't open its window. Install or repair the Microsoft Edge WebView2 Runtime and try again.")?;
        Ok(Self {
            webview,
            _context: context,
            window,
        })
    }

    #[cfg(not(windows))]
    pub fn new<T>(
        target: &EventLoopWindowTarget<T>,
        data: &Path,
        on_command: impl Fn(Command) + 'static,
    ) -> Result<Self, &'static str> {
        use tao::dpi::LogicalSize;
        use tao::window::WindowBuilder;
        let window = WindowBuilder::new()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(1160, 810))
            .with_min_inner_size(LogicalSize::new(530, 510))
            .with_background_color((15, 16, 17, 255))
            .with_visible(false)
            .build(target)
            .map_err(|_| "Hanasu couldn't create its main window.")?;
        let mut context = WebContext::new(Some(data.join("WebView")));
        let webview = build_view(dashboard_view(&mut context, on_command), &window)
            .map_err(|_| "Hanasu couldn't start its system WebView.")?;
        Ok(Self {
            webview,
            _context: context,
            window,
        })
    }

    /// Matches the Mac title bar to the page below it.
    #[cfg(target_os = "macos")]
    pub fn set_theme(&self, theme: Theme) {
        self.window.set_theme(match theme {
            Theme::Light => Some(tao::window::Theme::Light),
            Theme::Dark => Some(tao::window::Theme::Dark),
            Theme::System => None,
        });
    }

    #[cfg(not(windows))]
    pub fn window(&self) -> &Window {
        &self.window
    }

    #[cfg(windows)]
    fn hwnd(&self) -> HWND {
        self.window.0
    }

    #[cfg(windows)]
    pub fn show(&self) {
        unsafe {
            ShowWindow(self.hwnd(), SW_RESTORE);
            SetForegroundWindow(self.hwnd());
        }
    }

    #[cfg(not(windows))]
    pub fn window_action(&self, _: WindowAction) {
        // Linux keeps the desktop's own title bar.
    }

    #[cfg(windows)]
    pub fn window_action(&self, action: WindowAction) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, ReleaseCapture, VK_LBUTTON, VK_RBUTTON,
        };
        let window = self.hwnd();
        let command = |command: u32| unsafe {
            PostMessageW(window, WM_SYSCOMMAND, command as WPARAM, 0);
        };
        // Hands the press to Windows, which then runs its own move, snap, or resize.
        let press = |area: u32| unsafe {
            let button = if GetSystemMetrics(SM_SWAPBUTTON) == 0 {
                VK_LBUTTON
            } else {
                VK_RBUTTON
            };
            // A quick click may already be over; starting a move then would stick.
            if GetAsyncKeyState(i32::from(button)) < 0 {
                let mut point = windows_sys::Win32::Foundation::POINT::default();
                GetCursorPos(&mut point);
                let position = ((point.y as u16 as u32) << 16 | point.x as u16 as u32) as LPARAM;
                ReleaseCapture();
                PostMessageW(window, WM_NCLBUTTONDOWN, area as WPARAM, position);
            }
        };
        match action {
            WindowAction::Drag => press(HTCAPTION),
            WindowAction::ResizeTop => press(HTTOP),
            WindowAction::Minimize => command(SC_MINIMIZE),
            WindowAction::ToggleMaximize if unsafe { IsZoomed(window) } != 0 => command(SC_RESTORE),
            WindowAction::ToggleMaximize => command(SC_MAXIMIZE),
            WindowAction::Close => command(SC_CLOSE),
        }
    }

    #[cfg(windows)]
    pub fn hide_on_close(&self, hide: bool) {
        unsafe { SetWindowLongPtrW(self.hwnd(), GWLP_USERDATA, isize::from(hide)) };
    }

    #[cfg(not(windows))]
    pub fn show(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
    }

    #[cfg(windows)]
    pub fn open_link(&self, url: &str) -> Result<(), &'static str> {
        self.open_item(&wide(url))
            .map_err(|_| "Couldn't open the link in your browser.")
    }

    #[cfg(not(windows))]
    pub fn open_link(&self, url: &str) -> Result<(), &'static str> {
        open_url(url).map_err(|_| "Couldn't open the link in your browser.")
    }

    pub fn open_folder(&self, path: &Path) -> Result<(), &'static str> {
        let error = "Couldn't open the folder in your file manager.";
        std::fs::create_dir_all(path).map_err(|_| error)?;
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            let item: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            self.open_item(&item).map_err(|_| error)
        }
        #[cfg(not(windows))]
        {
            open_path(path).map_err(|_| error)
        }
    }

    #[cfg(windows)]
    fn open_item(&self, item: &[u16]) -> Result<(), ()> {
        let result = unsafe {
            ShellExecuteW(
                self.hwnd(),
                wide("open").as_ptr(),
                item.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        (result as isize > 32).then_some(()).ok_or(())
    }

    #[cfg(windows)]
    pub fn pick_wav(&self) -> Result<Option<std::path::PathBuf>, &'static str> {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::UI::Controls::Dialogs::*;

        let mut file = vec![0_u16; 32_768];
        let filter = wide("WAV audio\0*.wav\0");
        let title = wide("Choose a WAV recording");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd(),
            lpstrFilter: filter.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as u32,
            lpstrTitle: title.as_ptr(),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER,
            ..Default::default()
        };
        if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
            return if unsafe { CommDlgExtendedError() } == 0 {
                Ok(None)
            } else {
                Err("Couldn't open the audio file picker.")
            };
        }
        let len = file
            .iter()
            .position(|&value| value == 0)
            .unwrap_or(file.len());
        Ok(Some(std::ffi::OsString::from_wide(&file[..len]).into()))
    }

    #[cfg(target_os = "macos")]
    pub fn pick_wav(&self) -> Result<Option<std::path::PathBuf>, &'static str> {
        use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
        use objc2_foundation::{NSArray, NSString};

        let error = "Couldn't open the file picker.";
        let panel = NSOpenPanel::openPanel(objc2::MainThreadMarker::new().ok_or(error)?);
        panel.setPrompt(Some(&NSString::from_str("Transcribe")));
        panel.setMessage(Some(&NSString::from_str("Choose a WAV recording")));
        #[allow(deprecated)] // The replacement needs another framework for the same filter.
        panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&[NSString::from_str(
            "wav",
        )])));
        if panel.runModal() != NSModalResponseOK {
            return Ok(None);
        }
        panel
            .URL()
            .and_then(|url| url.path())
            .map(|path| Some(path.to_string().into()))
            .ok_or("Choose a local WAV file.")
    }

    #[cfg(target_os = "linux")]
    pub fn pick_wav(&self) -> Result<Option<std::path::PathBuf>, &'static str> {
        use gtk::prelude::{FileChooserExt, NativeDialogExt};
        use tao::platform::unix::WindowExtUnix;

        let dialog = gtk::FileChooserNative::new(
            Some("Choose a WAV recording"),
            Some(self.window.gtk_window()),
            gtk::FileChooserAction::Open,
            Some("Transcribe"),
            Some("Cancel"),
        );
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("WAV audio"));
        filter.add_pattern("*.[wW][aA][vV]");
        dialog.add_filter(filter);
        if dialog.run() == gtk::ResponseType::Accept {
            dialog
                .filename()
                .map(Some)
                .ok_or("Choose a local WAV file.")
        } else {
            Ok(None)
        }
    }

    #[cfg(windows)]
    fn words_dialog(&self, save: bool) -> Result<Option<std::path::PathBuf>, &'static str> {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::UI::Controls::Dialogs::*;

        let mut file = vec![0_u16; 32_768];
        if save {
            let name = wide(crate::transfer::DEFAULT_NAME);
            file[..name.len()].copy_from_slice(&name);
        }
        let (filter, title) = if save {
            (wide("JSON\0*.json\0"), wide("Export words and snippets"))
        } else {
            (
                wide(
                    "Word lists (*.json, *.csv, *.txt)\0*.json;*.csv;*.tsv;*.txt\0All files\0*.*\0",
                ),
                wide("Import words and snippets"),
            )
        };
        let extension = wide("json");
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd(),
            lpstrFilter: filter.as_ptr(),
            lpstrFile: file.as_mut_ptr(),
            nMaxFile: file.len() as u32,
            lpstrTitle: title.as_ptr(),
            lpstrDefExt: if save { extension.as_ptr() } else { null() },
            Flags: OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_EXPLORER
                | if save {
                    OFN_OVERWRITEPROMPT
                } else {
                    OFN_FILEMUSTEXIST
                },
            ..Default::default()
        };
        let chosen = unsafe {
            if save {
                GetSaveFileNameW(&mut dialog)
            } else {
                GetOpenFileNameW(&mut dialog)
            }
        };
        if chosen == 0 {
            return if unsafe { CommDlgExtendedError() } == 0 {
                Ok(None)
            } else {
                Err("Couldn't open the file picker.")
            };
        }
        let len = file
            .iter()
            .position(|&value| value == 0)
            .unwrap_or(file.len());
        Ok(Some(std::ffi::OsString::from_wide(&file[..len]).into()))
    }

    #[cfg(target_os = "macos")]
    fn words_dialog(&self, save: bool) -> Result<Option<std::path::PathBuf>, &'static str> {
        use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSSavePanel};
        use objc2_foundation::{NSArray, NSString};

        let error = "Couldn't open the file picker.";
        let main = objc2::MainThreadMarker::new().ok_or(error)?;
        let panel = if save {
            let panel = NSSavePanel::savePanel(main);
            panel.setNameFieldStringValue(&NSString::from_str(crate::transfer::DEFAULT_NAME));
            panel.setPrompt(Some(&NSString::from_str("Export")));
            panel
        } else {
            let panel = NSOpenPanel::openPanel(main);
            panel.setPrompt(Some(&NSString::from_str("Import")));
            #[allow(deprecated)] // The replacement needs another framework for the same filter.
            panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&[
                NSString::from_str("json"),
                NSString::from_str("csv"),
                NSString::from_str("tsv"),
                NSString::from_str("txt"),
            ])));
            objc2::rc::Retained::into_super(panel)
        };
        if panel.runModal() != NSModalResponseOK {
            return Ok(None);
        }
        panel
            .URL()
            .and_then(|url| url.path())
            .map(|path| Some(path.to_string().into()))
            .ok_or("Choose a local file.")
    }

    #[cfg(target_os = "linux")]
    fn words_dialog(&self, save: bool) -> Result<Option<std::path::PathBuf>, &'static str> {
        use gtk::prelude::{FileChooserExt, NativeDialogExt};
        use tao::platform::unix::WindowExtUnix;

        let dialog = gtk::FileChooserNative::new(
            Some(if save {
                "Export words and snippets"
            } else {
                "Import words and snippets"
            }),
            Some(self.window.gtk_window()),
            if save {
                gtk::FileChooserAction::Save
            } else {
                gtk::FileChooserAction::Open
            },
            Some(if save { "Export" } else { "Import" }),
            Some("Cancel"),
        );
        if save {
            dialog.set_do_overwrite_confirmation(true);
            dialog.set_current_name(crate::transfer::DEFAULT_NAME);
        } else {
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Word lists"));
            for pattern in [
                "*.[jJ][sS][oO][nN]",
                "*.[cC][sS][vV]",
                "*.[tT][sS][vV]",
                "*.[tT][xX][tT]",
            ] {
                filter.add_pattern(pattern);
            }
            dialog.add_filter(filter);
        }
        if dialog.run() == gtk::ResponseType::Accept {
            dialog.filename().map(Some).ok_or("Choose a local file.")
        } else {
            Ok(None)
        }
    }

    /// Asks where to save the exported words and snippets.
    pub fn save_words_file(&self) -> Result<Option<std::path::PathBuf>, &'static str> {
        self.words_dialog(true)
    }

    /// Asks for a word list or snippet file to import.
    pub fn pick_words_file(&self) -> Result<Option<std::path::PathBuf>, &'static str> {
        self.words_dialog(false)
    }

    pub fn event(&self, kind: &str, data: impl serde::Serialize) {
        if let Ok(payload) =
            serde_json::to_string(&serde_json::json!({ "type": kind, "data": data }))
        {
            let _ = self
                .webview
                .evaluate_script(&format!("window.hanasuReceive?.({payload})"));
        }
    }

    #[cfg(windows)]
    pub fn is_active(&self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd() }
    }

    #[cfg(target_os = "macos")]
    pub fn is_active(&self) -> bool {
        self.window.is_focused()
    }

    #[cfg(target_os = "linux")]
    pub fn is_active(&self) -> bool {
        use gtk::prelude::GtkWindowExt;
        use tao::platform::unix::WindowExtUnix;
        self.window.gtk_window().is_active()
    }
}

fn dashboard_view(
    context: &mut WebContext,
    on_command: impl Fn(Command) + 'static,
) -> WebViewBuilder<'_> {
    WebViewBuilder::new_with_web_context(context)
        .with_background_color((15, 16, 17, 255))
        .with_devtools(false)
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_navigation_handler(|url| url == ORIGIN || url == LOCAL_URL)
        .with_custom_protocol("hanasu".into(), |_, request| asset(request))
        .with_ipc_handler(move |request| {
            if request.uri() != ORIGIN || request.body().len() > 16_384 {
                return;
            }
            let body = Zeroizing::new(request.into_body());
            if let Ok(command) = serde_json::from_str(&body) {
                on_command(command);
            }
        })
        .with_url(LOCAL_URL)
}

#[cfg(target_os = "linux")]
pub(crate) fn build_view(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
    use tao::platform::unix::WindowExtUnix;
    use wry::WebViewBuilderExtUnix;
    builder.build_gtk(
        window
            .default_vbox()
            .ok_or(wry::Error::UnsupportedWindowHandle)?,
    )
}

#[cfg(target_os = "macos")]
pub(crate) fn build_view(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
    builder.build(window)
}

#[cfg(target_os = "macos")]
fn open_url(url: &str) -> Result<(), ()> {
    open_path(Path::new(url))
}

#[cfg(target_os = "macos")]
fn open_path(path: &Path) -> Result<(), ()> {
    let status = std::process::Command::new("/usr/bin/open")
        .arg(path)
        .status();
    status
        .is_ok_and(|status| status.success())
        .then_some(())
        .ok_or(())
}

#[cfg(target_os = "linux")]
fn open_path(path: &Path) -> Result<(), ()> {
    use gtk::gio::prelude::FileExt;
    open_url(gtk::gio::File::for_path(path).uri().as_str())
}

#[cfg(target_os = "linux")]
fn open_url(url: &str) -> Result<(), ()> {
    gtk::gio::AppInfo::launch_default_for_uri(url, None::<&gtk::gio::AppLaunchContext>)
        .map_err(|_| ())
}

fn asset(request: Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let mut response = Response::builder()
        .header("Content-Security-Policy", POLICY)
        .header("X-Content-Type-Options", "nosniff");
    let (kind, bytes): (&str, &'static [u8]) = match request.uri().path() {
        "/" => (
            "text/html; charset=utf-8",
            include_bytes!("../ui/index.html"),
        ),
        "/app.css" => ("text/css; charset=utf-8", include_bytes!("../ui/app.css")),
        "/app.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../ui/app.js"),
        ),
        "/words.css" => ("text/css; charset=utf-8", include_bytes!("../ui/words.css")),
        "/words.js" => (
            "text/javascript; charset=utf-8",
            include_bytes!("../ui/words.js"),
        ),
        "/fonts/inter.woff2" => ("font/woff2", include_bytes!("../ui/fonts/inter.woff2")),
        "/fonts/inter-OFL.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../ui/fonts/inter-OFL.txt"),
        ),
        _ => {
            response = response.status(StatusCode::NOT_FOUND);
            ("text/plain; charset=utf-8", b"Not found")
        }
    };
    response
        .header("Content-Type", kind)
        .body(Cow::Borrowed(bytes))
        .expect("static resource response")
}

#[cfg(windows)]
struct DashboardWindow(HWND);

#[cfg(windows)]
impl DashboardWindow {
    fn new(instance: HINSTANCE) -> Result<Self, &'static str> {
        let class_name = wide("HanasuDashboard");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            hIcon: unsafe { LoadIconW(instance, 101 as *const u16) },
            // The dashboard canvas color (#0F1011), shown before the page paints.
            hbrBackground: unsafe { CreateSolidBrush(0x0011_100F) },
            lpszClassName: class_name.as_ptr(),
            ..Default::default()
        };
        let hwnd = unsafe {
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_APPWINDOW,
                class_name.as_ptr(),
                wide(TITLE).as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                1160,
                870,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if hwnd.is_null() {
            return Err("Hanasu couldn't create its main window.");
        }
        let dark = 1_i32;
        unsafe {
            windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
                hwnd,
                windows_sys::Win32::Graphics::Dwm::DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
                (&raw const dark).cast(),
                size_of::<i32>() as u32,
            );
            // Applies WM_NCCALCSIZE below, which removes the system title bar.
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        Ok(Self(hwnd))
    }
}

#[cfg(windows)]
impl HasWindowHandle for DashboardWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let hwnd = NonZeroIsize::new(self.0 as isize).ok_or(HandleError::Unavailable)?;
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(hwnd));
        // The HWND is destroyed only after the WebView borrowing it is dropped.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

#[cfg(windows)]
impl Drop for DashboardWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    param: WPARAM,
    data: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            unsafe {
                if GetWindowLongPtrW(window, GWLP_USERDATA) == 0 {
                    PostQuitMessage(0);
                } else {
                    ShowWindow(window, SW_HIDE);
                }
            }
            0
        }
        WM_NCCALCSIZE if param != 0 && data != 0 => {
            // Keep the side and bottom frame for resizing and the shadow, but give
            // the title bar's space to the page.
            let area = data as *mut NCCALCSIZE_PARAMS;
            unsafe {
                let top = (*area).rgrc[0].top;
                let result = DefWindowProcW(window, message, param, data);
                (*area).rgrc[0].top = if IsZoomed(window) != 0 {
                    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
                    let dpi = GetDpiForWindow(window);
                    // A maximized window hangs over the screen edge by its frame.
                    top + GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
                } else {
                    top
                };
                result
            }
        }
        WM_GETMINMAXINFO => {
            if data == 0 {
                return 0;
            }
            let info = unsafe { &mut *(data as *mut MINMAXINFO) };
            let dpi =
                unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(window) }.max(96) as i32;
            info.ptMinTrackSize.x = 530 * dpi / 96;
            info.ptMinTrackSize.y = 510 * dpi / 96;
            0
        }
        _ => unsafe { DefWindowProcW(window, message, param, data) },
    }
}
