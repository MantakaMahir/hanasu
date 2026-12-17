use super::{APP_NAME, App, Event, TICK_MS, Tray, bind_events, prepare_data_dir};
use crate::dashboard::{Command, Dashboard};
use crate::delivery::{Delivery, Grab, PendingDelivery, Target};
use crate::settings::wide;
use crate::status::StatusWindow;
use global_hotkey::{GlobalHotKeyManager, hotkey::HotKey};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Sender};
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, GetLastError, HANDLE,
    HINSTANCE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[path = "windows_hook.rs"]
mod hook;
#[path = "windows_mouse.rs"]
mod mouse;

const WM_OPEN_DASHBOARD: u32 = WM_APP + 4;
const WM_WAKE: u32 = WM_APP + 1;
const TIMER_ID: usize = 1;

/// Windows apps hold their own shortcuts.
pub(super) fn system_shortcut() -> Option<String> {
    None
}

pub(super) fn set_system_action(_: usize, _: &str) -> Result<(), &'static str> {
    Ok(())
}

pub(super) fn set_system_shortcut(_: &str) -> Result<(), &'static str> {
    Err("Set this shortcut in Settings.")
}

pub(super) fn set_autostart(enabled: bool) -> Result<(), &'static str> {
    let error = "Couldn't change the Windows startup setting.";
    let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = wide(APP_NAME);
    let result = if enabled {
        use std::os::windows::ffi::OsStrExt;
        let exe = std::env::current_exe().map_err(|_| error)?;
        let value: Vec<_> = [u16::from(b'"')]
            .into_iter()
            .chain(exe.as_os_str().encode_wide())
            .chain([u16::from(b'"'), 0])
            .collect();
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                value.as_ptr().cast(),
                std::mem::size_of_val(value.as_slice()) as u32,
            )
        }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, path.as_ptr(), name.as_ptr()) }
    };
    (result == ERROR_SUCCESS || (!enabled && result == ERROR_FILE_NOT_FOUND))
        .then_some(())
        .ok_or(error)
}

#[derive(Clone)]
pub(super) struct Waker {
    events: Sender<Event>,
    window: usize,
}

impl Waker {
    pub(super) fn post(&self, event: Event) {
        if self.events.send(event).is_ok() {
            unsafe { PostMessageW(self.window as HWND, WM_WAKE, 0, 0) };
        }
    }
}

pub(super) struct Desktop {
    hotkeys: GlobalHotKeyManager,
    _focus_hook: Option<FocusHook>,
    generation: u64,
    timer_running: bool,
    window: Window,
}

impl Desktop {
    pub(super) fn register(&self, hotkey: HotKey) -> Result<(), &'static str> {
        // Windows reserves many Win-key combinations; the keyboard hook takes those.
        (self.hotkeys.register(hotkey).is_ok() || hook::register(hotkey))
            .then_some(())
            .ok_or("Windows couldn't register that shortcut. Choose one that isn't in use.")
    }

    pub(super) fn unregister(&self, hotkey: HotKey) {
        hook::unregister(hotkey);
        let _ = self.hotkeys.unregister(hotkey);
    }

    pub(super) fn capture_shortcut(&self, active: bool) {
        hook::capture(active);
    }

    pub(super) fn set_mouse_button(
        &mut self,
        button: Option<crate::settings::MouseButton>,
        waker: &Waker,
    ) -> Result<(), &'static str> {
        mouse::set(button, waker)
    }

    pub(super) fn can_use_mouse_button(&self) -> bool {
        true
    }

    pub(super) fn shortcut_limit(&self) -> Option<&'static str> {
        None
    }

    pub(super) fn focused_target(&mut self) -> Option<Target> {
        self.generation = FOCUS_GENERATION.get();
        Target::snapshot(unsafe { GetForegroundWindow() })
    }

    pub(super) fn deliver(&self, pending: &mut PendingDelivery) -> Option<Delivery> {
        pending.advance(self.window.0, self.generation == FOCUS_GENERATION.get())
    }

    /// Advances reading the selection. Returns the text once it is known.
    pub(super) fn grab(&self, grab: &mut Grab) -> Option<Option<String>> {
        grab.advance(self.window.0)
    }

    fn update_timer(&mut self, needed: bool) {
        if needed && !self.timer_running {
            self.timer_running = unsafe { SetTimer(self.window.0, TIMER_ID, TICK_MS, None) } != 0;
        } else if !needed && self.timer_running {
            unsafe { KillTimer(self.window.0, TIMER_ID) };
            self.timer_running = false;
        }
    }
}

pub fn run() -> Result<(), &'static str> {
    let name = wide("Local\\DesktopDictation-e4d221c7");
    let mutex = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    if mutex.is_null() {
        return Err("Couldn't start Hanasu.");
    }
    let _single_instance = Instance(mutex);
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        let owner = unsafe { FindWindowW(wide("DesktopDictationHost").as_ptr(), null()) };
        if !owner.is_null() {
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(owner, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(owner, WM_OPEN_DASHBOARD, 0, 0);
            }
            return Ok(());
        }
        return Err("Dictation is already running. Find it in the Windows notification area.");
    }

    let instance = unsafe { GetModuleHandleW(null()) };
    let window = Window::new(instance)?;
    let (send, events) = mpsc::channel();
    let waker = Waker {
        events: send,
        window: window.0 as usize,
    };
    bind_events(&waker);
    hook::init(waker.clone());
    let notify = waker.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            notify.post(Event::OpenDashboard);
        }
    }));

    let data_dir = prepare_data_dir()?;
    let notify = waker.clone();
    let dashboard = Dashboard::new(instance, &data_dir, move |command| {
        notify.post(Event::Dashboard(command));
    })?;
    let desktop = Desktop {
        hotkeys: GlobalHotKeyManager::new()
            .map_err(|_| "Couldn't start the global shortcut handler.")?,
        _focus_hook: FocusHook::new(),
        generation: 0,
        timer_running: false,
        window,
    };
    let notify = waker.clone();
    let status = StatusWindow::new(instance, move |finish| {
        notify.post(Event::Dashboard(if finish {
            Command::ToggleRecording
        } else {
            Command::CancelRecording
        }));
    })?;
    let mut app = App::new(
        desktop,
        Some(Tray::new()?),
        status,
        dashboard,
        waker,
        data_dir,
    )?;

    let mut message = MSG::default();
    loop {
        let needed = app.needs_timer();
        app.desktop.update_timer(needed);
        match unsafe { GetMessageW(&mut message, null_mut(), 0, 0) } {
            -1 => return Err("The Windows message loop stopped unexpectedly."),
            0 => break,
            _ => {}
        }
        match (message.hwnd == app.desktop.window.0, message.message) {
            (true, WM_WAKE) => {}
            (true, WM_TIMER) if message.wParam == TIMER_ID => app.tick(),
            (true, WM_OPEN_DASHBOARD) => app.dashboard.show(),
            _ => unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
        // A tray menu runs a nested Win32 loop and may already have dispatched the wake message.
        for event in events.try_iter() {
            if !app.handle(event) {
                return Ok(());
            }
        }
    }
    Ok(())
}

struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

thread_local! {
    static FOCUS_GENERATION: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

struct FocusHook(HWINEVENTHOOK);

impl FocusHook {
    fn new() -> Option<Self> {
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground_event),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        (!hook.is_null()).then_some(Self(hook))
    }
}

impl Drop for FocusHook {
    fn drop(&mut self) {
        unsafe { UnhookWinEvent(self.0) };
    }
}

unsafe extern "system" fn foreground_event(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // Out-of-context WinEvents are delivered on the thread that installed the hook.
    FOCUS_GENERATION.set(FOCUS_GENERATION.get().wrapping_add(1));
}

struct Window(HWND);

impl Window {
    fn new(instance: HINSTANCE) -> Result<Self, &'static str> {
        let name = wide("DesktopDictationHost");
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        let window = unsafe {
            RegisterClassW(&class);
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                name.as_ptr(),
                null(),
                0,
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
            return Err("Couldn't create the tray app window.");
        }
        Ok(Self(window))
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        unsafe { PostQuitMessage(0) };
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

pub fn message_box(text: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            wide(APP_NAME).as_ptr(),
            MB_OK | MB_ICONWARNING,
        )
    };
}
