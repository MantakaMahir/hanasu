use crate::settings::{PasteShortcut, wide};
use std::collections::BTreeSet;
use std::mem::size_of;
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, GlobalFree, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Target {
    window: HWND,
    focus: HWND,
    pid: u32,
}

impl Target {
    pub fn snapshot(window: HWND) -> Option<Self> {
        if window.is_null() {
            return None;
        }
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(window, &mut pid) };
        if thread == 0 || pid == unsafe { GetCurrentProcessId() } {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        if unsafe { GetGUIThreadInfo(thread, &mut info) } == 0 || info.hwndFocus.is_null() {
            return None;
        }
        Some(Self {
            window,
            focus: info.hwndFocus,
            pid,
        })
    }

    fn is_foreground(self) -> bool {
        Self::snapshot(unsafe { GetForegroundWindow() }) == Some(self)
    }

    fn safe_to_paste(self) -> bool {
        let class = class_name(self.window);
        if class.eq_ignore_ascii_case("ConsoleWindowClass")
            || class.eq_ignore_ascii_case("CASCADIA_HOSTING_WINDOW_CLASS")
        {
            return false;
        }
        let focus_class = class_name(self.focus);
        if focus_class.to_ascii_lowercase().contains("edit")
            && unsafe { GetWindowLongW(self.focus, GWL_STYLE) } as u32 & ES_PASSWORD as u32 != 0
        {
            return false;
        }
        // An unreadable process or token is treated like an elevated target.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid);
            if process.is_null() {
                return false;
            }
            let mut name = [0_u16; 1024];
            let mut len = name.len() as u32;
            let identified =
                QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) != 0;
            let mut token = null_mut();
            let mut elevation = TOKEN_ELEVATION::default();
            let mut size = 0;
            let unprivileged = if OpenProcessToken(process, TOKEN_QUERY, &mut token) != 0 {
                let success = GetTokenInformation(
                    token,
                    TokenElevation,
                    (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                    size_of::<TOKEN_ELEVATION>() as u32,
                    &mut size,
                ) != 0;
                CloseHandle(token);
                success && elevation.TokenIsElevated == 0
            } else {
                false
            };
            CloseHandle(process);
            identified
                && unprivileged
                && !terminal_process(&String::from_utf16_lossy(&name[..len as usize]))
        }
    }
}

pub struct PendingDelivery {
    text: Vec<u16>,
    target: Option<Target>,
    copy_by: Instant,
    clipboard: Option<ClipboardWrite>,
    shortcut: PasteShortcut,
    /// The "HTML Format" entry for apps that paste formatted text.
    html: Option<Vec<u8>>,
}

#[derive(Clone, Copy)]
struct ClipboardWrite {
    sequence: u32,
    at: Instant,
}

pub enum Delivery {
    Pasted,
    Copied,
    Failed(&'static str),
}

impl PendingDelivery {
    pub fn new(text: String, target: Option<Target>) -> Self {
        Self::with_shortcut(text, target, PasteShortcut::default())
    }

    pub fn with_shortcut(text: String, target: Option<Target>, shortcut: PasteShortcut) -> Self {
        Self {
            text: wide(&text.replace("\r\n", "\n").replace('\n', "\r\n")),
            target,
            copy_by: Instant::now() + Duration::from_secs(1),
            clipboard: None,
            shortcut,
            html: None,
        }
    }

    /// Also offers the text as HTML, for a rich snippet. Plain text stays the fallback.
    pub fn with_html(mut self, html: Option<String>) -> Self {
        self.html = html.map(|html| crate::words::windows_html_clipboard(&html));
        self
    }

    pub fn advance(&mut self, owner: HWND, focus_unchanged: bool) -> Option<Delivery> {
        const CLIPBOARD_CHANGED: &str =
            "The clipboard changed. You can copy the transcript from History when saved.";
        let written = match self.clipboard {
            Some(ready) => ready,
            None => match copy_to_clipboard(owner, &self.text, self.html.as_deref()) {
                Ok(Some(sequence)) => {
                    let ready = ClipboardWrite {
                        sequence,
                        at: Instant::now(),
                    };
                    self.clipboard = Some(ready);
                    ready
                }
                Ok(None) if Instant::now() < self.copy_by => return None,
                _ => {
                    return Some(Delivery::Failed(
                        "Couldn't copy the transcript. Check the Windows clipboard and try again.",
                    ));
                }
            },
        };

        let target = self
            .target
            .filter(|target| focus_unchanged && target.is_foreground());
        let age = written.at.elapsed();
        // Give the clipboard time to settle before queuing Paste.
        if target.is_some()
            && (age < Duration::from_millis(30)
                || (paste_keys_down() && age < Duration::from_millis(600)))
        {
            return None;
        }
        let can_paste = target.is_some_and(|target| !paste_keys_down() && target.safe_to_paste());

        // Reading a synthesized clipboard format can bump the sequence without
        // replacing the transcript. A clipboard manager may also re-publish it.
        match confirm_clipboard(owner, written.sequence, &self.text) {
            ClipboardState::Current(sequence) => {
                self.clipboard = Some(ClipboardWrite {
                    sequence,
                    ..written
                });
                let paste_here =
                    can_paste && target.is_some_and(Target::is_foreground) && !paste_keys_down();
                if unsafe { GetClipboardSequenceNumber() } == sequence {
                    return Some(if paste_here && paste(self.shortcut) {
                        Delivery::Pasted
                    } else {
                        Delivery::Copied
                    });
                }
            }
            ClipboardState::Replaced => return Some(Delivery::Failed(CLIPBOARD_CHANGED)),
            ClipboardState::Busy => {}
        }
        (age >= Duration::from_millis(800)).then_some(Delivery::Failed(CLIPBOARD_CHANGED))
    }
}

/// Adds an extra clipboard format after the text. Failing here keeps the plain text.
unsafe fn add_clipboard_format(format: u32, data: &[u8]) {
    if format == 0 {
        return;
    }
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if memory.is_null() {
            return;
        }
        let locked = GlobalLock(memory).cast::<u8>();
        if locked.is_null() {
            GlobalFree(memory);
            return;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), locked, data.len());
        GlobalUnlock(memory);
        if SetClipboardData(format, memory).is_null() {
            GlobalFree(memory);
        }
    }
}

fn copy_to_clipboard(owner: HWND, text: &[u16], html: Option<&[u8]>) -> Result<Option<u32>, ()> {
    if unsafe { OpenClipboard(owner) } == 0 {
        return Ok(None);
    }
    let bytes = std::mem::size_of_val(text);
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes);
        let wrote_text = if memory.is_null() {
            false
        } else {
            let locked = GlobalLock(memory).cast::<u16>();
            if !locked.is_null() {
                std::ptr::copy_nonoverlapping(text.as_ptr(), locked, text.len());
                GlobalUnlock(memory);
            }
            if locked.is_null()
                || EmptyClipboard() == 0
                || SetClipboardData(u32::from(CF_UNICODETEXT), memory).is_null()
            {
                GlobalFree(memory);
                false
            } else {
                true
            }
        };
        if wrote_text && let Some(html) = html {
            add_clipboard_format(RegisterClipboardFormatW(wide("HTML Format").as_ptr()), html);
        }
        if CloseClipboard() == 0 || !wrote_text {
            return Err(());
        }
        // Windows can update the sequence upon close. The owner check catches
        // a different window replacing the text before we take this snapshot.
        let sequence = GetClipboardSequenceNumber();
        Ok(Some(if GetClipboardOwner() == owner {
            sequence
        } else {
            0
        }))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ClipboardState {
    Current(u32),
    Busy,
    Replaced,
}

fn confirm_clipboard(owner: HWND, sequence: u32, expected: &[u16]) -> ClipboardState {
    unsafe {
        if sequence != 0 && GetClipboardSequenceNumber() == sequence {
            return ClipboardState::Current(sequence);
        }
        if OpenClipboard(owner) == 0 {
            return ClipboardState::Busy;
        }
        let data = GetClipboardData(u32::from(CF_UNICODETEXT));
        let mut matches = false;
        if !data.is_null() && GlobalSize(data) >= std::mem::size_of_val(expected) {
            let text = GlobalLock(data).cast::<u16>();
            if !text.is_null() {
                // Include the terminator so a transcript prefix cannot match longer text.
                matches = std::slice::from_raw_parts(text, expected.len()) == expected;
                GlobalUnlock(data);
            }
        }
        let sequence = GetClipboardSequenceNumber();
        let closed = CloseClipboard() != 0;
        if !closed {
            ClipboardState::Busy
        } else if matches {
            ClipboardState::Current(sequence)
        } else {
            ClipboardState::Replaced
        }
    }
}

/// The lowercase file name of the app that has focus, such as `slack.exe`.
pub fn focused_app() -> Option<String> {
    app_name(unsafe { GetForegroundWindow() })
}

/// Apps with a window open now, sorted and without duplicates.
pub fn open_apps() -> Vec<String> {
    unsafe extern "system" fn add(window: HWND, apps: LPARAM) -> BOOL {
        let mut cloaked = 0_u32;
        unsafe {
            // Suspended Store apps keep a window that is visible but cloaked.
            DwmGetWindowAttribute(
                window,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                size_of::<u32>() as u32,
            );
            if IsWindowVisible(window) != 0
                && cloaked == 0
                && GetWindowTextLengthW(window) > 0
                && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
                && let Some(app) = app_name(window)
            {
                (*(apps as *mut BTreeSet<String>)).insert(app);
            }
        }
        1
    }
    let mut apps = BTreeSet::new();
    unsafe { EnumWindows(Some(add), &raw mut apps as LPARAM) };
    apps.into_iter().collect()
}

fn app_name(window: HWND) -> Option<String> {
    let name = process_name(window)?;
    if name != "applicationframehost.exe" {
        return Some(name);
    }
    // Windows hosts Store apps in a shared frame. The app itself owns the content window.
    let content = unsafe {
        FindWindowExW(
            window,
            null_mut(),
            wide("Windows.UI.Core.CoreWindow").as_ptr(),
            std::ptr::null(),
        )
    };
    process_name(content)
}

fn process_name(window: HWND) -> Option<String> {
    let mut pid = 0;
    let mut path = [0_u16; 1024];
    let mut len = path.len() as u32;
    unsafe {
        if window.is_null()
            || GetWindowThreadProcessId(window, &mut pid) == 0
            || pid == GetCurrentProcessId()
        {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let identified = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        identified.then(|| file_name(&String::from_utf16_lossy(&path[..len as usize])))
    }
}

fn file_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_lowercase()
}

fn class_name(window: HWND) -> String {
    let mut name = [0_u16; 256];
    let len = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..len as usize])
}

fn terminal_process(path: &str) -> bool {
    matches!(
        file_name(path).as_str(),
        "windowsterminal.exe"
            | "windowsterminalpreview.exe"
            | "openconsole.exe"
            | "conhost.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "wezterm-gui.exe"
            | "alacritty.exe"
            | "conemu.exe"
            | "conemu64.exe"
            | "mintty.exe"
            | "putty.exe"
            | "kitty.exe"
            | "tabby.exe"
            | "hyper.exe"
            | "fluentterminal.exe"
            | "xterm.exe"
    )
}

fn paste_keys_down() -> bool {
    [
        VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_V, VK_INSERT,
    ]
    .into_iter()
    .any(|key| unsafe { GetAsyncKeyState(i32::from(key)) } < 0)
}

fn paste(shortcut: PasteShortcut) -> bool {
    let keys: &[VIRTUAL_KEY] = match shortcut {
        PasteShortcut::CtrlV => &[VK_CONTROL, VK_V],
        PasteShortcut::CtrlShiftV => &[VK_CONTROL, VK_SHIFT, VK_V],
        PasteShortcut::ShiftInsert => &[VK_SHIFT, VK_INSERT],
    };
    let flags = |vk| {
        if vk == VK_INSERT {
            KEYEVENTF_EXTENDEDKEY
        } else {
            0
        }
    };
    let inputs: Vec<_> = keys
        .iter()
        .map(|&vk| key(vk, flags(vk)))
        .chain(
            keys.iter()
                .rev()
                .map(|&vk| key(vk, flags(vk) | KEYEVENTF_KEYUP)),
        )
        .collect();
    let size = size_of::<INPUT>() as i32;
    let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size) };
    if sent > 0 && sent < inputs.len() as u32 {
        let released = &inputs[keys.len()..];
        unsafe {
            SendInput(released.len() as u32, released.as_ptr(), size);
        }
    }
    sent == inputs.len() as u32
}

fn key(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "writes to the current Windows station's clipboard"]
    fn accepts_republished_unicode_but_rejects_different_text() {
        let class = wide("STATIC");
        let make_owner = || unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            )
        };
        let owner = make_owner();
        let other = make_owner();
        assert!(!owner.is_null() && !other.is_null());
        let text = wide("বাংলা and English\r\nsecond line");
        let original = copy_to_clipboard(owner, &text, None).unwrap().unwrap();
        assert_eq!(
            confirm_clipboard(owner, original, &text),
            ClipboardState::Current(original)
        );
        let republished = copy_to_clipboard(other, &text, None).unwrap().unwrap();
        assert_ne!(original, republished);
        assert_eq!(
            confirm_clipboard(owner, original, &text),
            ClipboardState::Current(republished)
        );
        let different = wide("Another copy");
        copy_to_clipboard(other, &different, None).unwrap().unwrap();
        assert_eq!(
            confirm_clipboard(owner, republished, &text),
            ClipboardState::Replaced
        );
        unsafe {
            DestroyWindow(other);
            DestroyWindow(owner);
        }
    }
}
