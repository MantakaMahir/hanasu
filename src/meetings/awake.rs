//! Keeps the computer from going to sleep while a meeting records or is transcribed.
//! The screen may still turn off.

/// The computer stays awake until this is dropped, on the thread that made it.
pub struct Awake {
    #[cfg(windows)]
    _thread: std::marker::PhantomData<*const ()>,
    #[cfg(not(windows))]
    helper: Option<std::process::Child>,
}

#[cfg(windows)]
impl Awake {
    pub fn hold() -> Self {
        use windows_sys::Win32::System::Power::*;
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        Self {
            _thread: std::marker::PhantomData,
        }
    }
}

#[cfg(windows)]
impl Drop for Awake {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Power::*;
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    }
}

#[cfg(not(windows))]
impl Awake {
    pub fn hold() -> Self {
        use std::process::{Command, Stdio};
        // Both helpers stop by themselves if Hanasu closes without dropping this.
        #[cfg(target_os = "macos")]
        let command = {
            let mut command = Command::new("/usr/bin/caffeinate");
            command.args(["-i", "-w", &std::process::id().to_string()]);
            command
        };
        #[cfg(target_os = "linux")]
        let command = {
            let mut command = Command::new("systemd-inhibit");
            command.args([
                "--what=sleep",
                "--who=Hanasu",
                "--why=Recording a meeting",
                "cat",
            ]);
            command
        };
        let mut command = command;
        let helper = command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        Self { helper }
    }
}

#[cfg(not(windows))]
impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(helper) = &mut self.helper {
            // `cat` ends when its input closes, and `systemd-inhibit` ends with it.
            drop(helper.stdin.take());
            #[cfg(target_os = "macos")]
            let _ = helper.kill();
            let _ = helper.wait();
        }
    }
}
