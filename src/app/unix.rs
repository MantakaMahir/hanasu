use super::{APP_NAME, App, Event, TICK_MS, Tray, bind_events, prepare_data_dir};
use crate::dashboard::{Command, Dashboard};
use crate::delivery::{Delivery, PendingDelivery, Target};
use crate::status::StatusWindow;
use global_hotkey::{GlobalHotKeyManager, hotkey::HotKey};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{Duration, Instant};
use tao::event::{Event as NativeEvent, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::platform::unix::EventLoopBuilderExtUnix;

const APP_ID: &str = "com.mantakamahir.hanasu";

pub(super) fn set_autostart(enabled: bool) -> Result<(), &'static str> {
    use std::io::Write;

    let error = "Couldn't change the desktop startup setting.";
    let directory = dirs::config_dir().ok_or(error)?.join("autostart");
    let path = directory.join(format!("{APP_ID}.desktop"));
    if !enabled {
        return match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(failure) if failure.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(error),
        };
    }
    let exe = std::env::current_exe().map_err(|_| error)?;
    let exe = exe
        .to_str()
        .filter(|path| !path.chars().any(char::is_control))
        .ok_or(error)?;
    let mut exec = String::from("\"");
    // The desktop entry layer unescapes backslashes before parsing the Exec field.
    for character in exe.chars() {
        match character {
            '\\' => exec.push_str("\\\\\\\\"),
            '"' | '$' | '`' => {
                exec.push_str("\\\\");
                exec.push(character);
            }
            '%' => exec.push_str("%%"),
            _ => exec.push(character),
        }
    }
    exec.push('"');
    std::fs::create_dir_all(&directory).map_err(|_| error)?;
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| error)?;
    writeln!(
        file,
        "[Desktop Entry]\nType=Application\nName=Hanasu\nExec={exec}\nTerminal=false"
    )
    .map_err(|_| error)?;
    file.persist(path).map_err(|_| error)?;
    Ok(())
}

#[derive(Clone)]
pub(super) struct Waker(EventLoopProxy<Event>);

impl Waker {
    pub(super) fn post(&self, event: Event) {
        let _ = self.0.send_event(event);
    }
}

pub(super) struct Desktop {
    hotkeys: Option<GlobalHotKeyManager>,
    shortcut_limit: Option<&'static str>,
}

impl Desktop {
    fn new() -> Self {
        if !is_x11() {
            return Self {
                hotkeys: None,
                shortcut_limit: Some(
                    "On Wayland, use Try dictation on Home and paste the result yourself. Use an X11 session for hold-to-talk and auto-paste.",
                ),
            };
        }
        if !crate::delivery::x11_available() {
            return Self {
                hotkeys: None,
                shortcut_limit: Some(
                    "Hanasu couldn't connect to X11 for the global shortcut. You can still record from Home.",
                ),
            };
        }
        let hotkeys = GlobalHotKeyManager::new().ok();
        Self {
            shortcut_limit: hotkeys.is_none().then_some(
                "Hanasu couldn't start the global shortcut handler. You can still record from Home.",
            ),
            hotkeys,
        }
    }

    pub(super) fn register(&self, hotkey: HotKey) -> Result<(), &'static str> {
        self.hotkeys
            .as_ref()
            .ok_or("Global shortcuts aren't available in this desktop session.")?
            .register(hotkey)
            .map_err(|_| "Couldn't register that shortcut. Choose one that isn't in use.")
    }

    pub(super) fn unregister(&self, hotkey: HotKey) {
        if let Some(manager) = &self.hotkeys {
            let _ = manager.unregister(hotkey);
        }
    }

    pub(super) fn capture_shortcut(&self, _: bool) {}

    pub(super) fn shortcut_limit(&self) -> Option<&'static str> {
        self.shortcut_limit
    }

    pub(super) fn focused_target(&self) -> Option<Target> {
        self.hotkeys.as_ref()?;
        Target::snapshot()
    }

    pub(super) fn deliver(&self, pending: &mut PendingDelivery) -> Option<Delivery> {
        pending.advance()
    }
}

pub(super) fn is_x11() -> bool {
    use gtk::prelude::ObjectExt;
    let display = gtk::gdk::Display::default();
    display.is_some_and(|display| display.type_().name() == "GdkX11Display")
        && !std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind.eq_ignore_ascii_case("wayland"))
        && std::env::var_os("WAYLAND_DISPLAY").is_none_or(|value| value.is_empty())
}

pub fn run() -> Result<(), &'static str> {
    gtk::init().map_err(|_| "Hanasu needs an X11 or Wayland desktop session.")?;

    let data_dir = prepare_data_dir()?;
    let Some(_instance) = single_instance(&data_dir)? else {
        reopen_existing()?;
        return Ok(());
    };

    let mut event_loop = EventLoopBuilder::<Event>::with_user_event()
        .with_app_id(APP_ID)
        .build();
    let waker = Waker(event_loop.create_proxy());
    bind_events(&waker);
    let mut app = None;
    let mut error = None;
    let mut next_tick = Instant::now();
    let code = event_loop.run_return(|event, target, control| {
        if matches!(*control, ControlFlow::ExitWithCode(_)) {
            return;
        }
        match (event, app.as_mut()) {
            (NativeEvent::NewEvents(StartCause::Init), None) => {
                match start(target, waker.clone(), data_dir.clone()) {
                    Ok(started) => app = Some(started),
                    Err(message) => {
                        error = Some(message);
                        *control = ControlFlow::Exit;
                        return;
                    }
                }
            }
            (NativeEvent::NewEvents(StartCause::Init), Some(app)) => app.dashboard.show(),
            (NativeEvent::UserEvent(event), Some(app)) => {
                if !app.handle(event) {
                    *control = ControlFlow::Exit;
                    return;
                }
            }
            (
                NativeEvent::WindowEvent {
                    window_id, event, ..
                },
                Some(app),
            ) if window_id == app.dashboard.window().id() => match event {
                WindowEvent::CloseRequested if app.tray_visible() => {
                    app.dashboard.window().set_visible(false)
                }
                WindowEvent::CloseRequested => {
                    *control = ControlFlow::Exit;
                    return;
                }
                WindowEvent::Focused(true) => app.refresh_dashboard(),
                _ => {}
            },
            (NativeEvent::MainEventsCleared, Some(app))
                if app.needs_timer() && Instant::now() >= next_tick =>
            {
                app.tick();
                next_tick = Instant::now() + Duration::from_millis(u64::from(TICK_MS));
            }
            _ => {}
        }

        *control = if app.as_ref().is_some_and(App::needs_timer) {
            ControlFlow::WaitUntil(next_tick)
        } else {
            next_tick = Instant::now();
            ControlFlow::Wait
        };
    });
    let restart = app.as_ref().is_some_and(|app| app.restart_after_update);
    drop(app);
    drop(_instance);
    if restart {
        std::process::Command::new("/usr/bin/hanasu-dictation")
            .spawn()
            .map_err(|_| "Hanasu was updated but couldn't reopen. Start it from your app menu.")?;
    }
    match error {
        Some(error) => Err(error),
        None if code != 0 => Err("Hanasu's desktop event loop was interrupted."),
        None => Ok(()),
    }
}

fn start(
    target: &EventLoopWindowTarget<Event>,
    waker: Waker,
    data_dir: std::path::PathBuf,
) -> Result<App, &'static str> {
    let notify = waker.clone();
    let dashboard = Dashboard::new(target, &data_dir, move |command| {
        notify.post(Event::Dashboard(command));
    })?;
    let notify = waker.clone();
    let status = StatusWindow::new(target, is_x11(), move |finish| {
        notify.post(Event::Dashboard(if finish {
            Command::ToggleRecording
        } else {
            Command::CancelRecording
        }));
    });
    App::new(
        Desktop::new(),
        Tray::new().ok(),
        status,
        dashboard,
        waker,
        data_dir,
    )
}

fn single_instance(data_dir: &Path) -> Result<Option<File>, &'static str> {
    let error = "Couldn't open Hanasu's single-instance lock.";
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(data_dir.join("flow.lock")) // Share the lock with the earlier Flow preview.
        .map_err(|_| error)?;
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
        Ok(Some(file))
    } else if io::Error::last_os_error().kind() == io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(error)
    }
}

fn reopen_existing() -> Result<(), &'static str> {
    use gtk::{gio, prelude::ApplicationExt};
    let app = gio::Application::new(Some(APP_ID), gio::ApplicationFlags::empty());
    if app.register(gio::Cancellable::NONE).is_ok() && app.is_remote() {
        app.activate();
        return Ok(());
    }
    Err("Dictation is already running. Reopen it from the system tray.")
}

pub fn message_box(text: &str) {
    use gtk::prelude::{DialogExt, GtkWindowExt};
    if gtk::is_initialized_main_thread() {
        let dialog = gtk::MessageDialog::new(
            None::<&gtk::Window>,
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Warning,
            gtk::ButtonsType::Close,
            text,
        );
        dialog.set_title(APP_NAME);
        dialog.run();
    }
}
