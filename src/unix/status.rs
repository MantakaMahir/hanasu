use crate::dashboard::build_view;
use tao::dpi::LogicalSize;
use tao::event_loop::EventLoopWindowTarget;
use tao::platform::unix::{WindowBuilderExtUnix, WindowExtUnix};
use tao::window::{Window, WindowBuilder};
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
    level: u32,
}

impl StatusWindow {
    /// `on_click` receives true for finish and false for cancel.
    pub fn new<T>(
        target: &EventLoopWindowTarget<T>,
        can_position: bool,
        on_click: impl Fn(bool) + 'static,
    ) -> Self {
        let inner = if can_position {
            Pill::new(target, on_click)
        } else {
            None
        };
        Self { inner }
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
            let controls = recording && controls;
            pill.set_clickable(controls);
            let text = serde_json::Value::from(text);
            let _ = pill.view.evaluate_script(&format!(
                "window.hanasuPill = [{text}, '{state}', {controls}]; window.setPill?.(...window.hanasuPill);"
            ));
            pill.recording = recording;
            pill.level = 0;
            pill.show(at_top);
        }
    }

    pub fn hide(&self) {
        if let Some(pill) = &self.inner {
            pill.window.set_visible(false);
        }
    }

    pub fn meter(&mut self, level: u32) {
        if let Some(pill) = &mut self.inner
            && pill.recording
            && pill.level != level
        {
            pill.level = level;
            let level = (level.min(1000) as f32 / 1000.0).sqrt();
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
        let builder = WindowBuilder::new()
            .with_title("Hanasu recording indicator")
            .with_inner_size(LogicalSize::new(WIDTH, HEIGHT))
            .with_visible(false)
            .with_focused(false)
            .with_focusable(false)
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top(true)
            .with_transparent(true)
            .with_skip_taskbar(true);
        let window = builder.build(target).ok()?;
        configure(&window);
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
        Some(Self {
            view,
            window,
            recording: false,
            level: 0,
        })
    }

    fn set_clickable(&self, clickable: bool) {
        use gtk::prelude::WidgetExt;
        if let Some(window) = self.window.gtk_window().window() {
            window.set_pass_through(!clickable);
        }
    }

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

fn configure(window: &Window) {
    use gtk::prelude::{GtkWindowExt, WidgetExt};
    let gtk = window.gtk_window();
    gtk.set_accept_focus(false);
    gtk.set_focus_on_map(false);
    gtk.set_skip_pager_hint(true);
    gtk.set_type_hint(gtk::gdk::WindowTypeHint::Notification);
    gtk.stick();
    gtk.connect_realize(|window| {
        if let Some(window) = window.window() {
            window.set_pass_through(true);
        }
    });
}
