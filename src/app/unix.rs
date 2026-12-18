use super::{APP_NAME, App, Event, TICK_MS, Tray, bind_events, prepare_data_dir};
use crate::dashboard::{Command, Dashboard};
use crate::delivery::{Delivery, Grab, PendingDelivery, Target};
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

#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
mod os;

#[cfg(target_os = "linux")]
#[path = "linux_mouse.rs"]
mod mouse;

pub use os::message_box;
pub use os::set_autostart;
pub use os::{set_system_action, set_system_shortcut, system_shortcut};

const APP_ID: &str = "com.mantakamahir.hanasu";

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
    #[cfg(target_os = "linux")]
    mouse: Option<mouse::Grab>,
}

impl Desktop {
    fn new() -> Self {
        if let Some(limit) = os::shortcut_limit() {
            return Self {
                hotkeys: None,
                shortcut_limit: Some(limit),
                #[cfg(target_os = "linux")]
                mouse: None,
            };
        }
        let hotkeys = GlobalHotKeyManager::new().ok();
        Self {
            shortcut_limit: hotkeys.is_none().then_some(
                "Hanasu couldn't start the global shortcut handler. You can still record from Home.",
            ),
            hotkeys,
            #[cfg(target_os = "linux")]
            mouse: None,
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

    /// X11 lets Hanasu take a mouse button's clicks; Wayland and macOS don't here.
    pub(super) fn can_use_mouse_button(&self) -> bool {
        cfg!(target_os = "linux") && self.hotkeys.is_some()
    }

    pub(super) fn set_mouse_button(
        &mut self,
        button: Option<crate::settings::MouseButton>,
        waker: &Waker,
    ) -> Result<(), &'static str> {
        #[cfg(target_os = "linux")]
        {
            drop(self.mouse.take());
            if let Some(button) = button {
                if !self.can_use_mouse_button() {
                    return Err("A mouse button can start dictation only in an X11 session.");
                }
                self.mouse = Some(mouse::Grab::start(button, waker.clone())?);
            }
            Ok(())
        }
        #[cfg(target_os = "macos")]
        {
            let _ = waker;
            match button {
                None => Ok(()),
                Some(_) => Err("A mouse button can't start dictation on a Mac yet."),
            }
        }
    }

    pub(super) fn shortcut_limit(&self) -> Option<&'static str> {
        self.shortcut_limit
    }

    pub(super) fn focused_target(&self) -> Option<Target> {
        #[cfg(target_os = "linux")]
        if self.hotkeys.is_none() && !os::is_x11() {
            return Target::wayland();
        }
        self.hotkeys.as_ref()?;
        Target::snapshot()
    }

    pub(super) fn deliver(&self, pending: &mut PendingDelivery) -> Option<Delivery> {
        pending.advance()
    }

    /// Advances reading the selection. Returns the text once it is known.
    pub(super) fn grab(&self, grab: &mut Grab) -> Option<Option<String>> {
        grab.advance()
    }
}

pub fn run() -> Result<(), &'static str> {
    os::prepare()?;

    let data_dir = prepare_data_dir()?;
    let Some(_instance) = single_instance(&data_dir)? else {
        os::reopen_existing()?;
        return Ok(());
    };

    let mut builder = EventLoopBuilder::<Event>::with_user_event();
    os::configure(&mut builder);
    let mut event_loop = builder.build();
    let waker = Waker(event_loop.create_proxy());
    bind_events(&waker);
    let mut app = None;
    // Held until the app quits.
    let mut _session = None;
    let mut error = None;
    let mut next_tick = Instant::now();
    let code = event_loop.run_return(|event, target, control| {
        if matches!(*control, ControlFlow::ExitWithCode(_)) {
            return;
        }
        match (event, app.as_mut()) {
            (NativeEvent::NewEvents(StartCause::Init), None) => {
                _session = Some(os::started());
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
            // Clicking the Dock icon on a Mac.
            (NativeEvent::Reopen { .. }, Some(app)) => app.dashboard.show(),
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
    #[cfg(target_os = "linux")]
    let restart = app.as_ref().is_some_and(|app| app.restart_after_update);
    drop(app);
    drop(_instance);
    #[cfg(target_os = "linux")]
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
    #[cfg(target_os = "linux")]
    if let Some(application) = gtk::gio::Application::default() {
        use gtk::prelude::ActionMapExt;
        let toggle = gtk::gio::SimpleAction::new(os::TOGGLE, None);
        let notify = waker.clone();
        toggle.connect_activate(move |_, _| {
            notify.post(Event::Dashboard(Command::ToggleSystemShortcut));
        });
        application.add_action(&toggle);
        for (slot, action, _) in os::ASSIST_ACTIONS {
            let assist = gtk::gio::SimpleAction::new(action, None);
            let notify = waker.clone();
            assist.connect_activate(move |_, _| {
                notify.post(Event::Dashboard(Command::ToggleAssist { slot }));
            });
            application.add_action(&assist);
        }
    }
    let notify = waker.clone();
    let dashboard = Dashboard::new(target, &data_dir, move |command| {
        notify.post(Event::Dashboard(command));
    })?;
    let notify = waker.clone();
    let status = StatusWindow::new(target, move |finish| {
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
