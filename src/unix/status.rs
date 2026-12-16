use crate::audio::MAX_RECORDING;
use crate::dashboard::build_view;
use tao::dpi::LogicalSize;
use tao::event_loop::EventLoopWindowTarget;
#[cfg(target_os = "linux")]
use tao::platform::unix::{WindowBuilderExtUnix, WindowExtUnix};
use tao::window::{Window, WindowBuilder};
#[cfg(target_os = "linux")]
use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};
#[cfg(target_os = "linux")]
use wry::WebViewExtUnix;
use wry::{WebView, WebViewBuilder};

const WIDTH: i32 = 352;
const HEIGHT: i32 = 50;
const PILL: &str = include_str!("../../ui/pill.html");

pub struct StatusWindow {
    inner: Option<Pill>,
}

struct Pill {
    view: WebView,
    window: Window,
    recording: bool,
    level: f32,
}

impl StatusWindow {
    /// `on_click` receives true for finish and false for cancel.
    pub fn new<T>(target: &EventLoopWindowTarget<T>, on_click: impl Fn(bool) + 'static) -> Self {
        Self {
            inner: Pill::new(target, on_click),
        }
    }

    pub fn available(&self) -> bool {
        self.inner.is_some()
    }

    pub fn show(
        &mut self,
        text: &str,
        recording: bool,
        completed: bool,
        working: bool,
        controls: bool,
        at_top: bool,
    ) {
        if let Some(pill) = &mut self.inner {
            let state = if recording {
                "recording"
            } else if completed {
                "complete"
            } else if working {
                "working"
            } else {
                "idle"
            };
            // Only the recording buttons take clicks; everything else lets them through.
            // A click would also switch to Hanasu on a Mac, away from the app you dictate into.
            let controls = recording && controls && cfg!(target_os = "linux");
            pill.set_clickable(controls);
            let text = serde_json::Value::from(text);
            let _ = pill.view.evaluate_script(&format!(
                "window.hanasuPill = [{text}, '{state}', {controls}, {}]; window.setPill?.(...window.hanasuPill);",
                MAX_RECORDING.as_secs()
            ));
            pill.recording = recording;
            pill.level = 0.0;
            pill.show(at_top);
        }
    }

    /// Shows the words heard so far in place of the level bars while recording.
    pub fn live(&mut self, text: &str) {
        if let Some(pill) = &self.inner
            && pill.recording
        {
            let text = serde_json::Value::from(text);
            let _ = pill
                .view
                .evaluate_script(&format!("window.setLive?.({text})"));
        }
    }

    pub fn hide(&self) {
        if let Some(pill) = &self.inner {
            pill.window.set_visible(false);
        }
    }

    pub fn meter(&mut self, level: f32) {
        if let Some(pill) = &mut self.inner
            && pill.recording
            && pill.level != level
        {
            pill.level = level;
            let _ = pill
                .view
                .evaluate_script(&format!("window.setLevel?.({level})"));
        }
    }
}

impl Pill {
    fn new<T>(
        target: &EventLoopWindowTarget<T>,
        on_click: impl Fn(bool) + 'static,
    ) -> Option<Self> {
        #[cfg(target_os = "linux")]
        let display = crate::delivery::x11_display()?;
        let builder = WindowBuilder::new()
            .with_title("Hanasu recording indicator")
            .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
            .with_visible(false)
            .with_focused(false)
            .with_focusable(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top(true)
            .with_transparent(true);
        #[cfg(target_os = "linux")]
        let builder = builder.with_skip_taskbar(true);
        let window = builder.build(target).ok()?;
        #[cfg(target_os = "macos")]
        configure(&window);
        #[cfg(target_os = "linux")]
        configure(&window, &display);
        let view = build_view(
            WebViewBuilder::new()
                .with_transparent(true)
                .with_devtools(false)
                .with_ipc_handler(move |request| match request.body().as_str() {
                    "finish" => on_click(true),
                    "cancel" => on_click(false),
                    _ => {}
                })
                .with_html(PILL),
            &window,
        )
        .ok()?;
        // Accelerated drawing follows the dashboard's Wayland display and crashes on this one.
        #[cfg(target_os = "linux")]
        WebViewExt::settings(&view.webview())?
            .set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        Some(Self {
            view,
            window,
            recording: false,
            level: 0.0,
        })
    }

    #[cfg(target_os = "macos")]
    fn set_clickable(&self, clickable: bool) {
        let _ = self.window.set_ignore_cursor_events(!clickable);
    }

    #[cfg(target_os = "linux")]
    fn set_clickable(&self, clickable: bool) {
        use gtk::prelude::WidgetExt;
        let nowhere = gtk::cairo::Region::create();
        self.window
            .gtk_window()
            .input_shape_combine_region((!clickable).then_some(&nowhere));
    }

    #[cfg(target_os = "macos")]
    fn show(&self, at_top: bool) {
        use objc2_app_kit::NSScreen;
        use objc2_foundation::NSPoint;
        let (Some(window), Some(main)) = (ns_window(&self.window), objc2::MainThreadMarker::new())
        else {
            return;
        };
        // The main screen is the one with the focused window. Its origin is bottom left.
        if let Some(screen) = NSScreen::mainScreen(main) {
            let area = screen.visibleFrame();
            let y = if at_top {
                area.size.height - f64::from(HEIGHT) - 20.0
            } else {
                20.0
            };
            window.setFrameOrigin(NSPoint::new(
                area.origin.x + (area.size.width - f64::from(WIDTH)) / 2.0,
                area.origin.y + y,
            ));
        }
        // Showing it any other way would take focus from the app you dictate into.
        window.orderFrontRegardless();
    }

    #[cfg(target_os = "linux")]
    fn show(&self, at_top: bool) {
        use gtk::prelude::{DeviceExt, GtkWindowExt, MonitorExt, SeatExt, WidgetExt};
        let window = self.window.gtk_window();
        let display = window.display();
        let monitor = display
            .default_seat()
            .and_then(|seat| seat.pointer())
            .and_then(|pointer| {
                let (_, x, y) = pointer.position();
                display.monitor_at_point(x, y)
            })
            .or_else(|| display.primary_monitor());
        if let Some(monitor) = monitor {
            let area = monitor.workarea();
            window.move_(
                area.x() + (area.width() - WIDTH) / 2,
                if at_top {
                    area.y() + 20
                } else {
                    area.y() + area.height() - HEIGHT - 20
                },
            );
        }
        self.window.set_visible(true);
    }
}

#[cfg(target_os = "macos")]
fn ns_window(window: &Window) -> Option<&objc2_app_kit::NSWindow> {
    use tao::platform::macos::WindowExtMacOS;
    // tao owns the NSWindow for as long as `window` lives.
    unsafe {
        window
            .ns_window()
            .cast::<objc2_app_kit::NSWindow>()
            .as_ref()
    }
}

#[cfg(target_os = "macos")]
fn configure(window: &Window) {
    use objc2_app_kit::{NSStatusWindowLevel, NSWindowCollectionBehavior};
    if let Some(window) = ns_window(window) {
        window.setLevel(NSStatusWindowLevel);
        window.setHasShadow(false);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary,
        );
    }
}

#[cfg(target_os = "linux")]
fn configure(window: &Window, display: &gtk::gdk::Display) {
    use gtk::prelude::{GtkWindowExt, WidgetExt};
    let gtk = window.gtk_window();
    let screen = display.default_screen();
    gtk.set_screen(&screen);
    gtk.set_visual(screen.rgba_visual().as_ref());
    // Without this, GTK makes a fixed-size window 200 pixels tall.
    gtk.set_size_request(WIDTH, HEIGHT);
    gtk.set_accept_focus(false);
    gtk.set_focus_on_map(false);
    gtk.set_skip_pager_hint(true);
    gtk.set_type_hint(gtk::gdk::WindowTypeHint::Notification);
    gtk.stick();
}
