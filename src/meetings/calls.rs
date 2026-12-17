//! Notices when a call app starts and stops using the microphone, so Hanasu can offer to
//! record the call and stop when it ends. It only reads which apps hold the microphone,
//! which Windows keeps in the registry for its own privacy settings. It never listens.

use std::collections::HashSet;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_QWORD, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, IsWindowVisible};
use windows_sys::core::BOOL;

const MICROPHONE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";

/// Apps made for calls, by program or package name in lowercase.
const CALL_APPS: &[(&str, &str)] = &[
    ("zoom.exe", "Zoom"),
    ("ms-teams.exe", "Microsoft Teams"),
    ("teams.exe", "Microsoft Teams"),
    ("msteams_", "Microsoft Teams"),
    ("ciscocollabhost.exe", "Webex"),
    ("webexhost.exe", "Webex"),
    ("slack.exe", "Slack"),
    ("discord.exe", "Discord"),
    ("whatsapp.exe", "WhatsApp"),
    ("whatsapp.root.exe", "WhatsApp"),
    ("5319275a.whatsappdesktop_", "WhatsApp"),
    ("telegram.exe", "Telegram"),
    ("signal.exe", "Signal"),
];
const BROWSERS: &[&str] = &[
    "chrome.exe",
    "msedge.exe",
    "firefox.exe",
    "brave.exe",
    "opera.exe",
    "vivaldi.exe",
    "arc.exe",
];
/// Window titles of calls held in a browser tab.
const CALL_TITLES: &[(&str, &str)] = &[
    ("Google Meet", "Google Meet"),
    ("Zoom Meeting", "Zoom"),
    ("Microsoft Teams", "Microsoft Teams"),
    ("Webex", "Webex"),
];

/// The call an app on the microphone belongs to. A browser counts only with a call in its title.
fn call_name(app: &str, titles: &[String]) -> Option<&'static str> {
    if let Some((_, name)) = CALL_APPS
        .iter()
        .find(|(id, _)| app == *id || (id.ends_with('_') && app.starts_with(id)))
    {
        return Some(name);
    }
    if !BROWSERS.contains(&app) {
        return None;
    }
    titles.iter().find_map(|title| {
        if title.starts_with("Meet - ") || title.starts_with("Meet – ") {
            return Some("Google Meet");
        }
        CALL_TITLES
            .iter()
            .find(|(text, _)| title.contains(text))
            .map(|(_, name)| *name)
    })
}

#[derive(Default)]
pub struct Watcher {
    /// Apps that held the microphone when watching began. Windows can leave an app marked
    /// as recording after a crash, so these count only once they let go of it.
    ignored: Option<HashSet<String>>,
    current: Option<(String, &'static str)>,
}

impl Watcher {
    /// The name of the call that is going on now.
    pub fn poll(&mut self) -> Option<&'static str> {
        let apps = apps_on_microphone();
        self.update(&apps, &window_titles)
    }

    fn update(
        &mut self,
        apps: &HashSet<String>,
        titles: &dyn Fn() -> Vec<String>,
    ) -> Option<&'static str> {
        let ignored = self.ignored.get_or_insert_with(|| apps.clone());
        ignored.retain(|app| apps.contains(app));
        // A browser call goes on while another tab is in front, so the title is read only once.
        if let Some((app, name)) = &self.current
            && apps.contains(app)
        {
            return Some(name);
        }
        let candidates: Vec<&String> = apps.iter().filter(|app| !ignored.contains(*app)).collect();
        let titles = if candidates
            .iter()
            .any(|app| BROWSERS.contains(&app.as_str()))
        {
            titles()
        } else {
            Vec::new()
        };
        self.current = candidates
            .into_iter()
            .find_map(|app| Some((app.clone(), call_name(app, &titles)?)));
        self.current.as_ref().map(|(_, name)| *name)
    }
}

struct Key(HKEY);

impl Key {
    fn open(parent: HKEY, path: &str) -> Option<Self> {
        let path = crate::settings::wide(path);
        let mut key = null_mut();
        let status = unsafe { RegOpenKeyExW(parent, path.as_ptr(), 0, KEY_READ, &mut key) };
        (status == ERROR_SUCCESS).then_some(Self(key))
    }

    fn children(&self) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0.. {
            let mut name = [0_u16; 256];
            let mut length = name.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut length,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if status != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..length as usize]));
        }
        names
    }

    fn number(&self, child: &str, value: &str) -> Option<u64> {
        let (child, value) = (crate::settings::wide(child), crate::settings::wide(value));
        let mut number = 0_u64;
        let mut size = size_of::<u64>() as u32;
        let status = unsafe {
            RegGetValueW(
                self.0,
                child.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_QWORD,
                null_mut(),
                (&raw mut number).cast(),
                &mut size,
            )
        };
        (status == ERROR_SUCCESS).then_some(number)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

/// Program or package names, in lowercase, of the apps using the microphone now.
fn apps_on_microphone() -> HashSet<String> {
    let mut apps = HashSet::new();
    for path in [MICROPHONE.to_owned(), format!("{MICROPHONE}\\NonPackaged")] {
        let Some(key) = Key::open(HKEY_CURRENT_USER, &path) else {
            continue;
        };
        for child in key.children() {
            // Windows writes a stop time of zero while the app is still recording.
            if key.number(&child, "LastUsedTimeStop") == Some(0)
                && key.number(&child, "LastUsedTimeStart").unwrap_or(0) > 0
            {
                // Programs are listed by path with `#` in place of each backslash.
                let name = child.rsplit('#').next().unwrap_or(&child);
                apps.insert(name.to_lowercase());
            }
        }
    }
    apps
}

fn window_titles() -> Vec<String> {
    unsafe extern "system" fn add(window: HWND, titles: LPARAM) -> BOOL {
        let mut text = [0_u16; 256];
        unsafe {
            if IsWindowVisible(window) != 0 {
                let length = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
                if length > 0 {
                    (*(titles as *mut Vec<String>))
                        .push(String::from_utf16_lossy(&text[..length as usize]));
                }
            }
        }
        1
    }
    let mut titles = Vec::new();
    unsafe { EnumWindows(Some(add), &raw mut titles as LPARAM) };
    titles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn call_apps_count_and_other_apps_do_not() {
        assert_eq!(call_name("zoom.exe", &[]), Some("Zoom"));
        assert_eq!(
            call_name("msteams_8wekyb3d8bbwe", &[]),
            Some("Microsoft Teams")
        );
        assert_eq!(call_name("hanasu.exe", &[]), None);
        assert_eq!(call_name("obs64.exe", &["Google Meet".into()]), None);
        assert_eq!(call_name("chrome.exe", &["Voice typing".into()]), None);
        assert_eq!(
            call_name(
                "chrome.exe",
                &["Meet - abc-defg-hij - Google Chrome".into()]
            ),
            Some("Google Meet")
        );
    }

    #[test]
    fn a_call_lasts_while_its_app_holds_the_microphone() {
        let mut watcher = Watcher::default();
        let meet = || vec!["Meet - abc".to_owned()];
        let other_tab = || vec!["Inbox".to_owned()];
        // Already on the microphone when watching began, perhaps left over from a crash.
        assert_eq!(watcher.update(&apps(&["zoom.exe"]), &meet), None);
        assert_eq!(watcher.update(&apps(&["zoom.exe"]), &meet), None);
        assert_eq!(watcher.update(&apps(&[]), &meet), None);
        assert_eq!(watcher.update(&apps(&["zoom.exe"]), &meet), Some("Zoom"));
        assert_eq!(watcher.update(&apps(&[]), &meet), None);
        let chrome = apps(&["chrome.exe"]);
        assert_eq!(watcher.update(&chrome, &other_tab), None);
        assert_eq!(watcher.update(&chrome, &meet), Some("Google Meet"));
        assert_eq!(watcher.update(&chrome, &other_tab), Some("Google Meet"));
        assert_eq!(watcher.update(&apps(&[]), &other_tab), None);
    }

    /// Reads the real registry and windows; nothing is changed.
    #[test]
    fn reading_this_computer_does_not_fail() {
        assert!(Key::open(HKEY_CURRENT_USER, "Software").is_some());
        apps_on_microphone();
        window_titles();
    }
}
