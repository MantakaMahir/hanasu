//! The floating dictation pill: cancel, live bars, a clock, and finish.
//!
//! Each frame is drawn into a bitmap with antialiased shapes and handed to Windows
//! with per-pixel transparency. The window never takes focus, so the app being
//! dictated into keeps it even when a button is clicked.

use crate::audio::MAX_RECORDING;
use crate::settings::wide;
use std::cell::RefCell;
use std::f32::consts::TAU;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::time::Instant;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// Sizes are in pixels at 96 DPI.
const HEIGHT: f32 = 44.0;
const BUTTON: f32 = 16.0;
const CANCEL_X: f32 = 6.0 + BUTTON;
const FINISH_INSET: f32 = 8.0 + BUTTON;
const BAR: f32 = 2.5;
const BARS: usize = 18;
/// Seconds of speech each bar covers.
const BAR_TIME: f32 = 0.05;
const BAR_HEIGHT: f32 = 24.0;
const WORKING_BARS: usize = 10;
const MAX_TEXT: f32 = 380.0;
/// Extra width for the words heard so far, when live preview is on.
const LIVE_WIDTH: f32 = 260.0;

#[derive(Clone, Copy, PartialEq)]
enum Content {
    Recording { controls: bool },
    Working,
    Completed,
    Message,
}

type Click = Box<dyn Fn(bool)>;

thread_local! {
    /// Called with true for finish and false for cancel.
    static ON_CLICK: RefCell<Option<Click>> = const { RefCell::new(None) };
}

pub struct StatusWindow {
    window: HWND,
    content: Content,
    text: String,
    /// The end of the words heard so far, fitted to one line.
    live: String,
    visible: bool,
    /// The monitor's DPI scale and the pill's center and top edge.
    scale: f32,
    center: i32,
    top: i32,
    width: f32,
    target: f32,
    started: Instant,
    shown: Instant,
    drawn: Instant,
    /// Recent loudness, oldest first. The extra entry is the one sliding in.
    levels: [f32; BARS + 1],
    /// The loudest moment since the last entry, and the time since then.
    peak: f32,
    step: f32,
    second: u64,
    reduce_motion: bool,
}

impl StatusWindow {
    pub fn available(&self) -> bool {
        true
    }

    pub fn new(
        instance: HINSTANCE,
        on_click: impl Fn(bool) + 'static,
    ) -> Result<Self, &'static str> {
        let name = wide("DesktopDictationStatus");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        let window = unsafe {
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                name.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        if window.is_null() {
            return Err("Couldn't create the dictation indicator.");
        }
        ON_CLICK.set(Some(Box::new(on_click)));
        let mut animations = 1_i32;
        unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&raw mut animations).cast(),
                0,
            );
        }
        let now = Instant::now();
        Ok(Self {
            window,
            content: Content::Message,
            text: String::new(),
            live: String::new(),
            visible: false,
            scale: 1.0,
            center: 0,
            top: 0,
            width: 0.0,
            target: 0.0,
            started: now,
            shown: now,
            drawn: now,
            levels: [0.0; BARS + 1],
            peak: 0.0,
            step: 0.0,
            second: 0,
            reduce_motion: animations == 0,
        })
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
        let content = if recording {
            Content::Recording { controls }
        } else if completed {
            Content::Completed
        } else if working {
            Content::Working
        } else {
            Content::Message
        };
        let now = Instant::now();
        if !recording || !(self.visible && matches!(self.content, Content::Recording { .. })) {
            self.live.clear();
        }
        if recording && !(self.visible && matches!(self.content, Content::Recording { .. })) {
            self.started = now;
            self.levels = [0.0; BARS + 1];
            self.peak = 0.0;
            self.step = 0.0;
        }
        self.content = content;
        self.text = text.into();
        self.second = 0;
        unsafe {
            let display = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(display, &mut info) == 0 {
                return;
            }
            let mut dpi = 96;
            let mut dpi_y = 96;
            GetDpiForMonitor(display, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
            self.scale = dpi as f32 / 96.0;
            let area = info.rcWork;
            let margin = (24.0 * self.scale) as i32;
            self.center = (area.left + area.right) / 2;
            self.top = if at_top {
                area.top + margin
            } else {
                area.bottom - margin - (HEIGHT * self.scale) as i32
            };
            SetWindowTextW(self.window, wide(text).as_ptr());
            // Only the recording buttons take clicks; everything else lets them through.
            let clickable = content == (Content::Recording { controls: true });
            SetWindowLongPtrW(self.window, GWLP_USERDATA, isize::from(clickable));
            let style = GetWindowLongPtrW(self.window, GWL_EXSTYLE);
            let through = WS_EX_TRANSPARENT as isize;
            SetWindowLongPtrW(
                self.window,
                GWL_EXSTYLE,
                if clickable {
                    style & !through
                } else {
                    style | through
                },
            );
        }
        self.target = match content {
            Content::Recording { .. } => self.recording_width(),
            Content::Working | Content::Completed => text_start(content) + self.text_width() + 16.0,
            Content::Message => 2.0 * text_start(content) + self.text_width(),
        };
        if !self.visible {
            self.shown = now;
            self.drawn = now;
        }
        if !self.visible || self.reduce_motion {
            self.width = self.target;
        }
        self.visible = true;
        self.draw();
        unsafe {
            SetWindowPos(
                self.window,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
            );
        }
    }

    /// Shows the words heard so far beside the clock while recording.
    pub fn live(&mut self, text: &str) {
        if !self.visible || !matches!(self.content, Content::Recording { .. }) {
            return;
        }
        self.live = self.fit_tail(text, LIVE_WIDTH - 12.0);
        self.target = self.recording_width();
        if self.reduce_motion {
            self.width = self.target;
        }
        self.draw();
    }

    fn recording_width(&self) -> f32 {
        let base = if self.content == (Content::Recording { controls: true }) {
            228.0
        } else {
            164.0
        };
        if self.live.is_empty() {
            base
        } else {
            base + LIVE_WIDTH
        }
    }

    /// The end of `text` that fits in `width`, starting with an ellipsis when cut.
    fn fit_tail(&self, text: &str, width: f32) -> String {
        let words: Vec<&str> = text.split_whitespace().collect();
        let (surface, font) = unsafe {
            let surface = CreateCompatibleDC(null_mut());
            (surface, text_font(self.scale, false))
        };
        let previous = unsafe { SelectObject(surface, font) };
        let limit = (width * self.scale) as i32;
        let fits = |candidate: &str| {
            let wide: Vec<u16> = candidate.encode_utf16().collect();
            let mut size = SIZE::default();
            unsafe { GetTextExtentPoint32W(surface, wide.as_ptr(), wide.len() as i32, &mut size) };
            size.cx <= limit
        };
        let whole = words.join(" ");
        let fitted = if fits(&whole) {
            whole
        } else {
            (1..words.len())
                .map(|start| format!("…{}", words[start..].join(" ")))
                .find(|candidate| fits(candidate))
                .unwrap_or_else(|| {
                    let last: Vec<char> =
                        words.last().copied().unwrap_or_default().chars().collect();
                    (0..last.len())
                        .map(|start| format!("…{}", last[start..].iter().collect::<String>()))
                        .find(|candidate| fits(candidate))
                        .unwrap_or_default()
                })
        };
        unsafe {
            SelectObject(surface, previous);
            DeleteObject(font);
            DeleteDC(surface);
        }
        fitted
    }

    pub fn hide(&mut self) {
        self.visible = false;
        unsafe {
            ShowWindow(self.window, SW_HIDE);
        }
    }

    /// Draws the next animation frame, if there is one.
    pub fn meter(&mut self, level: f32) {
        if !self.visible {
            return;
        }
        let recording = matches!(self.content, Content::Recording { .. });
        let elapsed = self.drawn.elapsed().as_secs_f32().min(0.1);
        self.drawn = Instant::now();
        if recording {
            self.peak = self.peak.max(level);
            self.step += elapsed;
            while self.step >= BAR_TIME {
                self.step -= BAR_TIME;
                self.levels.rotate_left(1);
                self.levels[BARS] = self.peak;
                self.peak = level;
            }
        }
        if self.reduce_motion {
            // The bars still show the voice; only the decorative motion stops.
            if recording {
                self.draw();
            }
            return;
        }
        let moving = (self.width - self.target).abs() > 0.25;
        self.width = if moving {
            self.target + (self.width - self.target) * (-elapsed * 22.0).exp()
        } else {
            self.target
        };
        if recording || self.content == Content::Working || moving || self.opacity() < 1.0 {
            self.draw();
        } else if self.second != u64::MAX {
            // One last frame at the final size and opacity.
            self.second = u64::MAX;
            self.draw();
        }
    }

    fn opacity(&self) -> f32 {
        if self.reduce_motion {
            1.0
        } else {
            (self.shown.elapsed().as_secs_f32() / 0.14).min(1.0)
        }
    }

    fn text_width(&self) -> f32 {
        unsafe {
            let surface = CreateCompatibleDC(null_mut());
            let font = text_font(self.scale, false);
            let previous = SelectObject(surface, font);
            let mut bounds = RECT {
                right: (MAX_TEXT * self.scale) as i32,
                ..Default::default()
            };
            let text = wide(&self.text);
            DrawTextW(
                surface,
                text.as_ptr(),
                -1,
                &mut bounds,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
            );
            SelectObject(surface, previous);
            DeleteObject(font);
            DeleteDC(surface);
            (bounds.right + 1) as f32 / self.scale
        }
    }

    fn draw(&mut self) {
        let width = (self.width * self.scale).round().max(1.0) as i32;
        let height = (HEIGHT * self.scale).round() as i32;
        let origin = POINT {
            x: self.center - width / 2,
            y: self.top,
        };
        unsafe {
            let surface = CreateCompatibleDC(null_mut());
            let format = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let bitmap =
                CreateDIBSection(surface, &format, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(surface);
                return;
            }
            let previous = SelectObject(surface, bitmap);
            let mut canvas = Canvas {
                pixels: std::slice::from_raw_parts_mut(
                    bits.cast::<u32>(),
                    width as usize * height as usize,
                ),
                width: width as usize,
                scale: self.scale,
            };
            self.render(surface, &mut canvas, origin);
            let size = SIZE {
                cx: width,
                cy: height,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (self.opacity() * 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                self.window,
                null_mut(),
                &origin,
                &size,
                surface,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            );
            SelectObject(surface, previous);
            DeleteObject(bitmap);
            DeleteDC(surface);
        }
    }

    fn render(&mut self, surface: HDC, canvas: &mut Canvas<'_>, origin: POINT) {
        let colors = Colors::current();
        let middle = HEIGHT / 2.0;
        canvas.pixels.fill(colors.background);
        // Content is laid out for the final width, so it stays put while the pill resizes.
        let left = (self.width - self.target) / 2.0;
        let time = self.started.elapsed();
        match self.content {
            Content::Recording { controls } => {
                let start = left + if controls { 50.0 } else { 18.0 };
                let slide = self.step / BAR_TIME;
                for (index, pair) in self.levels.windows(2).enumerate() {
                    let level = pair[0] + (pair[1] - pair[0]) * slide;
                    let size = BAR + (BAR_HEIGHT - BAR) * level;
                    canvas.bar(start, index, size, colors.foreground, 0.9);
                }
                let seconds = time.as_secs();
                self.second = seconds;
                // The last ten seconds count down, because recording stops on its own.
                let remaining = MAX_RECORDING.as_secs().saturating_sub(seconds);
                let (shown, color) = if remaining <= 10 {
                    (remaining, colors.ending)
                } else {
                    (seconds, colors.muted)
                };
                let clock = format!("{}:{:02}", shown / 60, shown % 60);
                let clock_left = start + 95.0;
                canvas.text(surface, &clock, true, clock_left, 40.0, color);
                if !self.live.is_empty() {
                    canvas.text(
                        surface,
                        &self.live,
                        false,
                        start + 140.0,
                        LIVE_WIDTH - 8.0,
                        colors.foreground,
                    );
                }
                if controls {
                    let mut cursor = POINT::default();
                    unsafe { GetCursorPos(&mut cursor) };
                    let x = (cursor.x - origin.x) as f32 / self.scale;
                    let y = (cursor.y - origin.y) as f32 / self.scale;
                    let over = |center: f32| (x - center).hypot(y - middle) <= BUTTON;

                    let cancel = left + CANCEL_X;
                    let hover = over(cancel);
                    if hover {
                        canvas.circle(cancel, middle, BUTTON, colors.foreground, 0.1);
                    }
                    let ink = if hover {
                        colors.foreground
                    } else {
                        colors.muted
                    };
                    let arm = 3.6;
                    for side in [-arm, arm] {
                        canvas.line(
                            (cancel - arm, middle - side),
                            (cancel + arm, middle + side),
                            0.8,
                            ink,
                            1.0,
                        );
                    }

                    let finish = left + self.target - FINISH_INSET;
                    let strength = if over(finish) { 1.0 } else { 0.93 };
                    canvas.circle(finish, middle, BUTTON, colors.foreground, strength);
                    canvas.check(finish, middle, colors.background);
                }
            }
            Content::Working => {
                for index in 0..WORKING_BARS {
                    let height = (8 + index * 53 % 12) as f32;
                    let glow = if self.reduce_motion {
                        0.5
                    } else {
                        let phase = self.shown.elapsed().as_secs_f32() / 1.1 - index as f32 * 0.08;
                        0.5 + 0.3 * (phase * TAU).sin()
                    };
                    canvas.bar(left + 16.0, index, height * 0.4, colors.foreground, glow);
                }
            }
            Content::Completed => canvas.check(left + 22.0, middle, colors.success),
            Content::Message => {}
        }
        if !matches!(self.content, Content::Recording { .. }) {
            canvas.text(
                surface,
                &self.text,
                false,
                left + text_start(self.content),
                MAX_TEXT,
                colors.foreground,
            );
        }
        canvas.finish(self.width, colors.border);
    }
}

impl Drop for StatusWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

fn text_start(content: Content) -> f32 {
    match content {
        Content::Working => 16.0 + WORKING_BARS as f32 * 2.0 * BAR + 6.0,
        Content::Completed => 36.0,
        _ => 18.0,
    }
}

struct Colors {
    background: u32,
    foreground: u32,
    muted: u32,
    success: u32,
    ending: u32,
    border: u32,
}

impl Colors {
    fn current() -> Self {
        let mut contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        unsafe {
            SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&raw mut contrast).cast(),
                0,
            );
        }
        if contrast.dwFlags & HCF_HIGHCONTRASTON != 0 {
            let foreground = swap_red_blue(unsafe { GetSysColor(COLOR_WINDOWTEXT) });
            Self {
                background: swap_red_blue(unsafe { GetSysColor(COLOR_WINDOW) }),
                foreground,
                muted: foreground,
                success: foreground,
                ending: foreground,
                border: foreground,
            }
        } else {
            Self {
                background: 0x0B0B0D,
                foreground: 0xF5F5F5,
                muted: 0xA3A3A3,
                success: 0x4CB782,
                ending: 0xFF6B6B,
                border: 0x2B2B2F,
            }
        }
    }
}

/// GDI colors are 0xBBGGRR; bitmap pixels are 0xRRGGBB.
fn swap_red_blue(color: u32) -> u32 {
    (color & 0xFF) << 16 | color & 0xFF00 | color >> 16 & 0xFF
}

struct Canvas<'a> {
    pixels: &'a mut [u32],
    width: usize,
    scale: f32,
}

impl Canvas<'_> {
    /// A line with round ends, from `a` to `b`, reaching `radius` to each side.
    fn line(&mut self, a: (f32, f32), b: (f32, f32), radius: f32, color: u32, alpha: f32) {
        let [ax, ay, bx, by, radius] = [a.0, a.1, b.0, b.1, radius].map(|value| value * self.scale);
        let height = self.pixels.len() / self.width;
        let range = |low: f32, high: f32, limit: usize| {
            let low = (low - radius - 1.0).max(0.0) as usize;
            let high = (high + radius + 2.0).max(0.0) as usize;
            low.min(limit)..high.min(limit)
        };
        for y in range(ay.min(by), ay.max(by), height) {
            for x in range(ax.min(bx), ax.max(bx), self.width) {
                let distance = distance((x as f32 + 0.5, y as f32 + 0.5), (ax, ay), (bx, by));
                let cover = (radius - distance + 0.5).clamp(0.0, 1.0) * alpha;
                let pixel = &mut self.pixels[y * self.width + x];
                *pixel = mix(*pixel, color, cover);
            }
        }
    }

    fn circle(&mut self, x: f32, y: f32, radius: f32, color: u32, alpha: f32) {
        self.line((x, y), (x, y), radius, color, alpha);
    }

    fn bar(&mut self, start: f32, index: usize, height: f32, color: u32, alpha: f32) {
        let x = start + index as f32 * 2.0 * BAR + BAR / 2.0;
        let reach = (height / 2.0 - BAR / 2.0).max(0.0);
        let middle = HEIGHT / 2.0;
        self.line(
            (x, middle - reach),
            (x, middle + reach),
            BAR / 2.0,
            color,
            alpha,
        );
    }

    fn check(&mut self, x: f32, y: f32, color: u32) {
        let corner = (x - 1.4, y + 3.4);
        self.line((x - 4.6, y + 0.2), corner, 0.9, color, 1.0);
        self.line(corner, (x + 4.8, y - 3.6), 0.9, color, 1.0);
    }

    fn text(&mut self, surface: HDC, text: &str, clock: bool, left: f32, width: f32, color: u32) {
        let text = wide(text);
        let height = (self.pixels.len() / self.width) as i32;
        let style = DT_LEFT | DT_WORDBREAK | DT_NOPREFIX;
        unsafe {
            let font = text_font(self.scale, clock);
            let previous = SelectObject(surface, font);
            SetBkMode(surface, TRANSPARENT as i32);
            SetTextColor(surface, swap_red_blue(color));
            let mut rect = RECT {
                left: (left * self.scale).round() as i32,
                right: ((left + width) * self.scale).round() as i32 + 1,
                ..Default::default()
            };
            let mut bounds = rect;
            let used = DrawTextW(surface, text.as_ptr(), -1, &mut bounds, style | DT_CALCRECT);
            rect.top = ((height - used) / 2).max(0);
            rect.bottom = height;
            DrawTextW(surface, text.as_ptr(), -1, &mut rect, style);
            // GDI may batch; the pixels are read directly after this.
            GdiFlush();
            SelectObject(surface, previous);
            DeleteObject(font);
        }
    }

    /// Cuts the pill shape, adds its border, and premultiplies for the compositor.
    fn finish(&mut self, width: f32, border: u32) {
        let radius = HEIGHT / 2.0 * self.scale;
        let a = (radius, radius);
        let b = ((width * self.scale - radius).max(radius), radius);
        for (index, pixel) in self.pixels.iter_mut().enumerate() {
            let point = (
                (index % self.width) as f32 + 0.5,
                (index / self.width) as f32 + 0.5,
            );
            let edge = radius - distance(point, a, b);
            let cover = edge.clamp(0.0, 1.0);
            let line = (self.scale.max(1.0) + 0.5 - edge).clamp(0.0, 1.0);
            let color = mix(*pixel, border, line);
            let channel = |shift: u32| ((color >> shift & 0xFF) as f32 * cover).round() as u32;
            *pixel = ((cover * 255.0).round() as u32) << 24
                | channel(16) << 16
                | channel(8) << 8
                | channel(0);
        }
    }
}

/// The distance from `point` to the segment between `a` and `b`.
fn distance(point: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (x, y) = (point.0 - a.0, point.1 - a.1);
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx * dx + dy * dy;
    let along = if length > 0.0 {
        ((x * dx + y * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (x - dx * along).hypot(y - dy * along)
}

fn mix(from: u32, to: u32, amount: f32) -> u32 {
    let channel = |shift: u32| {
        let (from, to) = ((from >> shift & 0xFF) as f32, (to >> shift & 0xFF) as f32);
        ((from + (to - from) * amount).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn text_font(scale: f32, clock: bool) -> HFONT {
    let (size, face) = if clock {
        (12.0, "Consolas")
    } else {
        (13.0, "Segoe UI")
    };
    unsafe {
        CreateFontW(
            -(size * scale).round() as i32,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            ANTIALIASED_QUALITY as u32,
            0,
            wide(face).as_ptr(),
        )
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONUP => {
            let mut rect = RECT::default();
            unsafe { GetClientRect(window, &mut rect) };
            let x = i32::from(lparam as i16);
            // Each button's target is the square end of the pill it sits in.
            let reach = rect.bottom;
            let clickable = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } != 0;
            if clickable && (x < reach || x > rect.right - reach) {
                ON_CLICK.with_borrow(|click| {
                    if let Some(click) = click {
                        click(x >= reach);
                    }
                });
            }
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_is_opaque_inside_and_clear_at_the_corners() {
        let (width, height) = (100, 44);
        let mut pixels = vec![0x0B0B0D; width * height];
        let mut canvas = Canvas {
            pixels: &mut pixels,
            width,
            scale: 1.0,
        };
        canvas.circle(50.0, 22.0, 10.0, 0xFFFFFF, 1.0);
        canvas.finish(width as f32, 0x2B2B2F);
        assert_eq!(pixels[0], 0);
        assert_eq!(pixels[22 * width + 50], 0xFFFF_FFFF);
        assert_eq!(pixels[22 * width + 30], 0xFF0B_0B0D);
    }
}
