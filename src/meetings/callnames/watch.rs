//! Reads the call app's window through UI Automation, the interface screen readers use. It only
//! reads: nothing is clicked, focused or moved, and what the window says is dropped once the
//! names are out.

use super::parse::{Node, Reading, Role, Window, is_teams_call, read};
use super::{App, Timeline};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    AutomationElementMode_None, CUIAutomation8, IUIAutomation2, IUIAutomationCacheRequest,
    IUIAutomationElement, TreeScope_Subtree, UIA_AriaRolePropertyId, UIA_AutomationIdPropertyId,
    UIA_ClassNamePropertyId, UIA_ControlTypePropertyId, UIA_HelpTextPropertyId, UIA_NamePropertyId,
};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsWindowVisible,
};
use windows_sys::core::BOOL;

const EVERY: Duration = Duration::from_millis(500);
/// An app that doesn't answer in this time gives up its reading.
const TIMEOUT_MS: u32 = 1500;
/// Call apps mark the person talking about this late.
const APP_LAG_MS: u64 = 750;
const MAX_WINDOWS: usize = 4;
/// How much of one window is copied, and how deep.
const MAX_NODES: usize = 6000;
const MAX_DEPTH: usize = 60;
/// Names and labels are short.
const MAX_TEXT: usize = 300;

/// Follows who is talking in a call until `stop` is set. `call` is the name from `calls.rs`, and
/// `elapsed_ms` is the meeting time, or `None` while the recording is paused. The timeline stays
/// empty for an app that can't be read. After `stop` the thread can take a few seconds to end
/// when the call app is slow to answer.
pub fn watch(
    call: &'static str,
    elapsed_ms: impl Fn() -> Option<u64> + Send + 'static,
    stop: Arc<AtomicBool>,
) -> JoinHandle<Timeline> {
    std::thread::spawn(move || {
        let mut timeline = Timeline::default();
        let Some(app) = App::from_call(call) else {
            return timeline;
        };
        let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if let Ok(reader) = Reader::new(app) {
            follow(reader, &mut timeline, &elapsed_ms, &stop);
        }
        if started.is_ok() {
            unsafe { CoUninitialize() };
        }
        timeline
    })
}

fn follow(
    mut reader: Reader,
    timeline: &mut Timeline,
    elapsed_ms: &dyn Fn() -> Option<u64>,
    stop: &AtomicBool,
) {
    let own_name = own_name();
    let mut latest = 0;
    while !stop.load(Ordering::Relaxed) {
        let began = Instant::now();
        if let Some(ms) = elapsed_ms() {
            let reading = reader.read(own_name.as_deref(), stop);
            timeline.record(ms.saturating_sub(APP_LAG_MS), &reading);
            latest = ms;
        }
        // A window that is slow to read is read less often, to leave the call app alone.
        let next = EVERY.max(began.elapsed() * 4);
        while began.elapsed() < next && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // The last reading ends with the recording.
    timeline.record(elapsed_ms().unwrap_or(latest), &Reading::default());
}

struct Reader {
    app: App,
    automation: IUIAutomation2,
    request: IUIAutomationCacheRequest,
    /// The Teams window that was the call last time. Teams keeps big chat and calendar windows
    /// open beside it, so it is read alone while it is still the call.
    last: Option<HWND>,
}

impl Reader {
    fn new(app: App) -> windows::core::Result<Self> {
        unsafe {
            let automation: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            automation.SetConnectionTimeout(TIMEOUT_MS)?;
            automation.SetTransactionTimeout(TIMEOUT_MS)?;
            automation.SetAutoSetFocus(false)?;
            // A whole window comes over in one call with only these properties. Asking for one
            // element at a time would bother the app thousands of times. What someone types is
            // not among them.
            let request = automation.CreateCacheRequest()?;
            for property in [
                UIA_ControlTypePropertyId,
                UIA_NamePropertyId,
                UIA_HelpTextPropertyId,
                UIA_AutomationIdPropertyId,
                UIA_ClassNamePropertyId,
                UIA_AriaRolePropertyId,
            ] {
                request.AddProperty(property)?;
            }
            request.SetTreeScope(TreeScope_Subtree)?;
            // The raw view keeps a page's plain containers, which the rules for Meet count.
            request.SetTreeFilter(&automation.RawViewCondition()?)?;
            request.SetAutomationElementMode(AutomationElementMode_None)?;
            Ok(Self {
                app,
                automation,
                request,
                last: None,
            })
        }
    }

    /// What the call's windows show now. Empty when there are none or they can't be read.
    fn read(&mut self, own_name: Option<&str>, stop: &AtomicBool) -> Reading {
        let mut found = call_windows(self.app);
        found.sort_by_key(|(window, _)| Some(*window) != self.last);
        let mut windows = Vec::new();
        let mut cut = false;
        for (window, title) in found.into_iter().take(MAX_WINDOWS) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let Some((tree, whole)) = self.tree(window) else {
                // The call itself didn't answer, so the other windows say nothing.
                if self.last == Some(window) {
                    return Reading::default();
                }
                cut = true;
                continue;
            };
            let teams = self.app == App::Teams;
            if teams && !is_teams_call(&tree) {
                continue;
            }
            cut |= !whole;
            windows.push(Window { title, tree });
            if teams {
                self.last = Some(window);
                break;
            }
        }
        let mut reading = read(self.app, &windows, own_name);
        if cut {
            // Part of a window is missing, so someone may be too.
            reading.more = true;
            if reading.by_mute {
                reading.speaking.clear();
            }
        }
        reading
    }

    /// A copy of a window's elements, and whether it is whole.
    fn tree(&self, window: HWND) -> Option<(Node, bool)> {
        // An app that hangs would only use up the timeout.
        if unsafe { IsHungAppWindow(window) } != 0 {
            return None;
        }
        let window = windows::Win32::Foundation::HWND(window);
        let root = unsafe {
            self.automation
                .ElementFromHandleBuildCache(window, &self.request)
        };
        let mut left = MAX_NODES;
        let mut whole = true;
        Some((copy(&root.ok()?, 0, &mut left, &mut whole), whole))
    }
}

fn copy(element: &IUIAutomationElement, depth: usize, left: &mut usize, whole: &mut bool) -> Node {
    let text = |value: windows::core::Result<windows::core::BSTR>| -> String {
        let value = value.map(|value| value.to_string()).unwrap_or_default();
        value.trim().chars().take(MAX_TEXT).collect()
    };
    *left -= 1;
    unsafe {
        let name = text(element.CachedName());
        let help = text(element.CachedHelpText());
        let live = ["alert", "status", "log", "marquee", "timer"];
        let mut node = Node {
            role: element
                .CachedControlType()
                .map(|kind| Role::from_control_type(kind.0))
                .unwrap_or_default(),
            help: if help == name { String::new() } else { help },
            name,
            id: text(element.CachedAutomationId()),
            // Not cut: a page can give an element a long list of classes.
            class: element
                .CachedClassName()
                .map(|class| class.to_string())
                .unwrap_or_default(),
            live: live.contains(&text(element.CachedAriaRole()).as_str()),
            children: Vec::new(),
        };
        // An element without children has no list of them.
        let Ok(children) = element.GetCachedChildren() else {
            return node;
        };
        for index in 0..children.Length().unwrap_or(0) {
            if *left == 0 || depth == MAX_DEPTH {
                *whole = false;
                break;
            }
            if let Ok(child) = children.GetElement(index) {
                node.children.push(copy(&child, depth + 1, left, whole));
            }
        }
        node
    }
}

/// The visible windows that can hold the call, with their titles, front to back.
fn call_windows(app: App) -> Vec<(HWND, String)> {
    unsafe extern "system" fn add(window: HWND, windows: LPARAM) -> BOOL {
        let mut text = [0_u16; 256];
        unsafe {
            if IsWindowVisible(window) != 0 {
                let length = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
                if length > 0 {
                    let title = String::from_utf16_lossy(&text[..length as usize]);
                    (*(windows as *mut Vec<(HWND, String)>)).push((window, title));
                }
            }
        }
        1
    }
    let mut windows: Vec<(HWND, String)> = Vec::new();
    unsafe { EnumWindows(Some(add), &raw mut windows as LPARAM) };
    windows.retain(|(window, title)| {
        program(*window).is_some_and(|program| app.may_hold_call(&program, title))
    });
    windows
}

/// The lowercase file name of the program a window belongs to.
fn program(window: HWND) -> Option<String> {
    let mut path = [0_u16; 1024];
    let mut length = path.len() as u32;
    let found = unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window, &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let found =
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length);
        CloseHandle(process);
        found
    };
    let path = String::from_utf16_lossy(&path[..length as usize]);
    let name = path.rsplit('\\').next().unwrap_or_default();
    (found != 0).then(|| name.to_lowercase())
}

/// The user's full name in Windows. A single word is too likely to be someone else's name too.
fn own_name() -> Option<String> {
    let mut name = [0_u16; 256];
    let mut length = name.len() as u32;
    if !unsafe { GetUserNameExW(NameDisplay, name.as_mut_ptr(), &mut length) } {
        return None;
    }
    let name = String::from_utf16_lossy(&name[..length as usize]);
    (name.split_whitespace().count() > 1).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ptr::{null, null_mut};

    /// Lists windows and sets up UI Automation. No window is read or touched.
    #[test]
    fn looking_for_a_call_does_not_fail() {
        for app in [App::Zoom, App::Teams, App::Meet] {
            call_windows(app);
        }
        own_name();
        let stop = Arc::new(AtomicBool::new(true));
        assert!(watch("Zoom", || Some(0), stop).join().unwrap().is_empty());
        let running = Arc::new(AtomicBool::new(false));
        assert!(watch("Slack", || None, running).join().unwrap().is_empty());
    }

    /// Reads a list of the test's own, on a desktop of its own that is never shown.
    #[test]
    fn a_window_is_copied_with_its_elements() {
        use crate::settings::wide;
        use windows_sys::Win32::Foundation::GENERIC_ALL;
        use windows_sys::Win32::System::StationsAndDesktops::{
            CloseDesktop, CreateDesktopW, SetThreadDesktop,
        };
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GetMessageW, LB_ADDSTRING, MSG, PostThreadMessageW,
            SendMessageW, WM_QUIT, WS_POPUP, WS_VISIBLE,
        };
        let name = wide("hanasu-test");
        let desktop =
            unsafe { CreateDesktopW(name.as_ptr(), null(), null(), 0, GENERIC_ALL, null()) };
        assert!(!desktop.is_null());
        let desktop = desktop as usize;
        let (sender, receiver) = std::sync::mpsc::channel();
        let owner = std::thread::spawn(move || unsafe {
            assert_ne!(SetThreadDesktop(desktop as _), 0);
            let (class, title) = (wide("LISTBOX"), wide("People"));
            let (class, title, none) = (class.as_ptr(), title.as_ptr(), null_mut());
            let style = WS_POPUP | WS_VISIBLE;
            let window = CreateWindowExW(
                0,
                class,
                title,
                style,
                0,
                0,
                90,
                90,
                none,
                none,
                none,
                null(),
            );
            for name in ["Dana Smith", "Ann Lee"] {
                SendMessageW(window, LB_ADDSTRING, 0, wide(name).as_ptr() as LPARAM);
            }
            sender
                .send((window as usize, GetCurrentThreadId()))
                .unwrap();
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, none, 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        });
        let (window, thread) = receiver.recv().unwrap();
        let tree = std::thread::spawn(move || {
            unsafe {
                assert_ne!(SetThreadDesktop(desktop as _), 0);
                CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
            }
            Reader::new(App::Zoom).unwrap().tree(window as HWND)
        })
        .join();
        unsafe { PostThreadMessageW(thread, WM_QUIT, 0, 0) };
        owner.join().unwrap();
        unsafe { CloseDesktop(desktop as _) };
        let (tree, whole) = tree.unwrap().unwrap();
        assert!(whole && tree.role == Role::List);
        let items = tree.children.iter();
        let items: Vec<_> = items.map(|item| (item.role, item.name.as_str())).collect();
        let names = ["Dana Smith", "Ann Lee"];
        assert_eq!(items, names.map(|name| (Role::ListItem, name)));
    }

    /// Run by hand during a call: `cargo test reads_the_call_going_on -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a call in Zoom, Teams or Meet"]
    fn reads_the_call_going_on() {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
        let own_name = own_name();
        for app in [App::Zoom, App::Teams, App::Meet] {
            let mut reader = Reader::new(app).unwrap();
            for _ in 0..20 {
                let began = Instant::now();
                let reading = reader.read(own_name.as_deref(), &AtomicBool::new(false));
                println!("{app:?} in {:?}: {reading:?}", began.elapsed());
                std::thread::sleep(EVERY);
            }
        }
    }
}
