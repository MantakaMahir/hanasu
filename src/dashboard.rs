use crate::library::{Snippet, Style};
#[cfg(windows)]
use crate::settings::wide;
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
use windows_sys::Win32::Graphics::Gdi::{COLOR_WINDOW, GetSysColorBrush};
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
const TITLE: &str = "Hanasu — Desktop Dictation";
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    Ready,
    RefreshMicrophones,
    SaveProvider {
        update: ProviderUpdate,
        #[serde(default)]
        key: String,
    },
    CheckCodex,
    InstallCodex,
    OpenCodexInstallGuide,
    SignInCodex,
    CancelCodexSetup,
    SaveSettings {
        shortcut: String,
        auto_paste: bool,
        save_history: bool,
        microphone: Option<String>,
        show_overlay: bool,
        start_hidden: bool,
    },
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
    SetStyle {
        style: Style,
    },
    ToggleRecording,
    Quit,
}

#[derive(Deserialize)]
#[serde(tag = "provider", rename_all = "snake_case")]
pub enum ProviderUpdate {
    Custom {
        url: String,
        model: String,
        cleanup_model: String,
    },
    Codex {
        path: String,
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
            .with_background_color((255, 255, 235, 255))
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
    pub fn show(&self) {
        self.window.set_minimized(false);
        self.window.set_visible(true);
        self.window.set_focus();
    }

    #[cfg(windows)]
    pub fn open_codex_install_guide(&self) -> Result<(), &'static str> {
        let result = unsafe {
            ShellExecuteW(
                self.hwnd(),
                wide("open").as_ptr(),
                wide(crate::codex::INSTALL_GUIDE).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        (result as isize > 32)
            .then_some(())
            .ok_or("Couldn't open the Codex install guide in your browser.")
    }

    #[cfg(not(windows))]
    pub fn open_codex_install_guide(&self) -> Result<(), &'static str> {
        open_url(crate::codex::INSTALL_GUIDE)
            .map_err(|_| "Couldn't open the Codex install guide in your browser.")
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
}

fn dashboard_view(
    context: &mut WebContext,
    on_command: impl Fn(Command) + 'static,
) -> WebViewBuilder<'_> {
    WebViewBuilder::new_with_web_context(context)
        .with_background_color((255, 255, 235, 255))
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

#[cfg(not(windows))]
fn open_url(url: &'static str) -> Result<(), ()> {
    let mut child = std::process::Command::new("xdg-open")
        .arg(url)
        .spawn()
        .map_err(|_| ())?;
    let _ = std::thread::Builder::new()
        .name("open-install-guide".into())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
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
        "/fonts/eb-garamond.woff2" => (
            "font/woff2",
            include_bytes!("../ui/fonts/eb-garamond.woff2"),
        ),
        "/fonts/figtree.woff2" => ("font/woff2", include_bytes!("../ui/fonts/figtree.woff2")),
        "/fonts/eb-garamond-OFL.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../ui/fonts/eb-garamond-OFL.txt"),
        ),
        "/fonts/figtree-OFL.txt" => (
            "text/plain; charset=utf-8",
            include_bytes!("../ui/fonts/figtree-OFL.txt"),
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
            hbrBackground: unsafe { GetSysColorBrush(COLOR_WINDOW) },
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
                ShowWindow(window, SW_HIDE);
            }
            0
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
