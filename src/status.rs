use crate::settings::wide;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct StatusWindow {
    window: HWND,
    needs_meter: bool,
    level: u32,
    reduce_motion: bool,
}

impl StatusWindow {
    pub fn available(&self) -> bool {
        true
    }

    pub fn new(instance: HINSTANCE) -> Result<Self, &'static str> {
        let name = wide("DesktopDictationStatus");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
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
        unsafe {
            SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
        }
        let mut animations = 1_i32;
        unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut animations as *mut i32).cast(),
                0,
            );
        }
        Ok(Self {
            window,
            needs_meter: false,
            level: 0,
            reduce_motion: animations == 0,
        })
    }

    pub fn show(
        &mut self,
        text: &str,
        recording: bool,
        completed: bool,
        working: bool,
        at_top: bool,
    ) {
        self.needs_meter = recording;
        self.level = 0;
        let mode = if recording {
            1
        } else if completed {
            2
        } else if working {
            3
        } else {
            0
        };
        unsafe {
            let active = GetForegroundWindow();
            let display = MonitorFromWindow(active, MONITOR_DEFAULTTOPRIMARY);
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
            let scaled = |pixels: i32| pixels * dpi as i32 / 96;
            let area = info.rcWork;
            let width = scaled(
                (if recording { 236 } else { 174 })
                    + 6 * (text.chars().count().saturating_sub(20) as i32),
            )
            .min(scaled(420))
            .min(area.right - area.left);
            let height = scaled(44);
            SetWindowTextW(self.window, wide(text).as_ptr());
            SetWindowLongPtrW(self.window, GWLP_USERDATA, mode);
            let shape = CreateRoundRectRgn(0, 0, width + 1, height + 1, height, height);
            if !shape.is_null() && SetWindowRgn(self.window, shape, 0) == 0 {
                DeleteObject(shape);
            }
            SetWindowPos(
                self.window,
                HWND_TOPMOST,
                area.left + (area.right - area.left - width) / 2,
                if at_top {
                    area.top + scaled(24)
                } else {
                    area.bottom - height - scaled(24)
                },
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.window, null(), 0);
        }
    }

    pub fn hide(&self) {
        unsafe {
            ShowWindow(self.window, SW_HIDE);
        }
    }

    pub fn meter(&mut self, level: u32) {
        if !self.needs_meter || self.reduce_motion || self.level == level {
            return;
        }
        self.level = level;
        unsafe {
            SetWindowLongPtrW(self.window, GWLP_USERDATA, (level as isize) << 2 | 1);
            InvalidateRect(self.window, null(), 0);
        }
    }
}

impl Drop for StatusWindow {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.window);
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_PAINT {
        paint(window);
        return 0;
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn paint(window: HWND) {
    unsafe {
        let mut text = [0_u16; 256];
        let length = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
        let mut paint = PAINTSTRUCT::default();
        let surface = BeginPaint(window, &mut paint);
        let mut rect = RECT::default();
        GetClientRect(window, &mut rect);
        let dpi = GetDpiForWindow(window).max(96) as i32;
        let inset = 16 * dpi / 96;
        let mark = 8 * dpi / 96;
        let mid = (rect.bottom - rect.top) / 2;
        let signal = GetWindowLongPtrW(window, GWLP_USERDATA);
        let mode = signal & 3;
        let recording = mode == 1;
        let mut high_contrast = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            high_contrast.cbSize,
            (&mut high_contrast as *mut HIGHCONTRASTW).cast(),
            0,
        );
        let high_contrast = high_contrast.dwFlags & HCF_HIGHCONTRASTON != 0;
        let foreground = if high_contrast {
            GetSysColor(COLOR_WINDOWTEXT)
        } else {
            0x00ebffff
        };
        let background = if high_contrast {
            GetSysColor(COLOR_WINDOW)
        } else {
            0x001a1a1a
        };
        let base = CreateSolidBrush(background);
        FillRect(surface, &rect, base);
        DeleteObject(base);
        let accent: COLORREF = if high_contrast {
            foreground
        } else {
            match mode {
                1 => 0x0046a9ff,
                2 => 0x00b5e3aa,
                3 => 0x00ffd7f0,
                _ => foreground,
            }
        };
        let brush = CreateSolidBrush(accent);
        let old_brush = SelectObject(surface, brush);
        let old_pen = SelectObject(surface, GetStockObject(NULL_PEN));
        Ellipse(surface, inset, mid - mark / 2, inset + mark, mid + mark / 2);
        SelectObject(surface, old_pen);
        SelectObject(surface, old_brush);
        DeleteObject(brush);
        if recording {
            let level = ((signal >> 2) as f32 / 1000.0).sqrt();
            let wave = CreateSolidBrush(foreground);
            for (index, peak) in [7, 13, 21, 15, 9, 5].into_iter().enumerate() {
                let x = inset + mark + (10 + index as i32 * 5) * dpi / 96;
                let height = ((4.0 + peak as f32 * (0.25 + level * 0.75)) as i32) * dpi / 96;
                let bar = RECT {
                    left: x,
                    top: mid - height / 2,
                    right: x + 2 * dpi / 96,
                    bottom: mid + height / 2,
                };
                FillRect(surface, &bar, wave);
            }
            DeleteObject(wave);
            rect.left += 38 * dpi / 96;
        }
        rect.left += 2 * inset + mark;
        rect.right -= inset;
        let font = CreateFontW(
            -15 * dpi / 96,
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
            0,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let previous = SelectObject(surface, font);
        SetBkMode(surface, TRANSPARENT as i32);
        SetTextColor(surface, foreground);
        let style = DT_LEFT | DT_WORDBREAK | DT_NOPREFIX;
        let mut bounds = rect;
        let height = DrawTextW(
            surface,
            text.as_ptr(),
            length,
            &mut bounds,
            style | DT_CALCRECT,
        );
        rect.top += ((rect.bottom - rect.top - height) / 2).max(0);
        DrawTextW(surface, text.as_ptr(), length, &mut rect, style);
        if !previous.is_null() {
            SelectObject(surface, previous);
        }
        DeleteObject(font);
        EndPaint(window, &paint);
    }
}
