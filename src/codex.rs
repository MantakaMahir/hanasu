use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{Read, Write};
#[cfg(not(windows))]
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{CREATE_NEW_CONSOLE, CREATE_NO_WINDOW};
use zeroize::Zeroizing;

const ORIGIN: &str = "https://chatgpt.com";
pub const TRANSCRIPTION_URL: &str = "https://chatgpt.com/backend-api/transcribe";
pub const SIGN_IN: &str = "Sign in to Codex with ChatGPT from Hanasu's setup screen.";
pub const NOT_INSTALLED: &str = "Hanasu couldn't find Codex. Open Setup to install it.";
pub const INSTALL_GUIDE: &str = "https://github.com/openai/codex#installing-and-running-codex-cli";
#[cfg(windows)]
pub const INSTALL_DESCRIPTION: &str = "Hanasu will download a helper from OpenAI (about 114 MB), then open ChatGPT sign-in in your browser.";
#[cfg(not(windows))]
pub const INSTALL_DESCRIPTION: &str =
    "Hanasu will run OpenAI’s installer for your user account. No administrator access is needed.";
#[cfg(windows)]
pub const SIGN_IN_DESCRIPTION: &str = "Complete sign-in in your browser. If it didn't open, Codex shows a link in the terminal window.";
#[cfg(not(windows))]
pub const SIGN_IN_DESCRIPTION: &str = "Complete sign-in in your browser. If it didn't open, cancel here, then run codex login in a terminal.";
const RPC_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MESSAGE: usize = 512 * 1024;

pub struct Credentials {
    pub token: Zeroizing<String>,
    pub workspace_id: String,
}

#[derive(Clone, Copy, Debug)]
pub enum SetupError {
    NotInstalled,
    SignInRequired,
    Other(&'static str),
}

impl SetupError {
    pub fn message(self) -> &'static str {
        match self {
            Self::NotInstalled => NOT_INSTALLED,
            Self::SignInRequired => SIGN_IN,
            Self::Other(message) => message,
        }
    }
}

impl From<&'static str> for SetupError {
    fn from(message: &'static str) -> Self {
        Self::Other(message)
    }
}

pub fn check_login(data_dir: &Path, path: Option<&str>) -> Result<Option<String>, SetupError> {
    let mut server = AppServer::start(data_dir, path)?;
    server.checked_credentials(false).map(|(_, email)| email)
}

pub fn logout(data_dir: &Path, path: Option<&str>) -> Result<(), SetupError> {
    let mut server = AppServer::start(data_dir, path)?;
    server.request::<Value>("account/logout", Value::Null)?;
    Ok(())
}

#[cfg(windows)]
fn system_tar() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("SystemRoot")?);
    let executable = root.join(r"System32\tar.exe");
    (executable.is_absolute() && executable.is_file()).then_some(executable)
}

pub fn can_install() -> bool {
    #[cfg(windows)]
    return system_tar().is_some();
    #[cfg(not(windows))]
    return shell_program("curl").is_some()
        && shell_program("tar").is_some()
        && dirs::home_dir().is_some();
}

#[cfg(windows)]
pub fn install(data_dir: &Path, mut progress: impl FnMut(u8)) -> Result<(), &'static str> {
    use sha2::{Digest, Sha256};

    const MEMBER: &str = "codex-x86_64-pc-windows-msvc.exe";
    const URL: &str = "https://github.com/openai/codex/releases/download/rust-v0.163.0/codex-x86_64-pc-windows-msvc.exe.tar.gz";
    const SIZE: u64 = 113_807_177;
    const HASH: &str = "dbdd5ab5ecce1358e69fac8db1cb3538659c48e99498f3d2ea0e3e7ae878ef8c";
    const NETWORK: &str =
        "Couldn't download the helper. Check your internet connection and try again.";
    const VERIFY: &str = "The helper download didn't pass verification. Try downloading it again.";
    const SAVE: &str =
        "Couldn't save the helper. Check that you have about 500 MB of free space and try again.";

    let tar = system_tar().ok_or(
        "Windows couldn't open the helper archive. See Troubleshoot setup for other options.",
    )?;
    let target = managed_executable(data_dir);
    let directory = target
        .parent()
        .expect("managed helper has a parent directory");
    std::fs::create_dir_all(directory).map_err(|_| SAVE)?;
    let staging = tempfile::tempdir_in(directory).map_err(|_| SAVE)?;
    let archive = staging.path().join("codex.tar.gz");
    let mut file = std::fs::File::create(&archive).map_err(|_| SAVE)?;
    let mut download = reqwest::blocking::Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .build()
        .and_then(|client| client.get(URL).send())
        .and_then(|response| response.error_for_status())
        .map_err(|_| NETWORK)?
        .take(SIZE + 1);
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    let mut received = 0;
    let mut last_percent = 0;
    loop {
        let count = download.read(&mut buffer).map_err(|_| NETWORK)?;
        if count == 0 {
            break;
        }
        received += count as u64;
        if received > SIZE {
            return Err(VERIFY);
        }
        hash.update(&buffer[..count]);
        file.write_all(&buffer[..count]).map_err(|_| SAVE)?;
        let percent = (received * 100 / SIZE) as u8;
        if percent != last_percent {
            progress(percent);
            last_percent = percent;
        }
    }
    let mut digest = String::with_capacity(64);
    for byte in hash.finalize() {
        use std::fmt::Write;
        let _ = write!(digest, "{byte:02x}");
    }
    if received != SIZE || digest != HASH {
        return Err(VERIFY);
    }
    drop(file);
    let extracted = Command::new(tar)
        .current_dir(staging.path())
        .arg("-xf")
        .arg(&archive)
        .arg(MEMBER)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|status| status.success());
    if !extracted {
        return Err("Couldn't unpack the helper. Check available disk space and try again.");
    }
    std::fs::rename(staging.path().join(MEMBER), target).map_err(|_| SAVE)
}

#[cfg(windows)]
fn managed_executable(data_dir: &Path) -> PathBuf {
    data_dir.join(r"codex\0.163.0\codex.exe")
}

#[cfg(not(windows))]
pub fn install(data_dir: &Path) -> Result<Child, &'static str> {
    let curl = shell_program("curl").ok_or("Install curl or open the Codex install guide.")?;
    // The installer verifies the selected package's checksum. Pin the installer itself to an
    // OpenAI release and verify it before running any downloaded code.
    const SCRIPT: &str = r#"
set -eu
file=$(mktemp)
trap 'rm -f "$file"' EXIT
trap 'exit 1' HUP INT TERM
"$1" --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --connect-timeout 15 --max-time 90 --max-filesize 131072 \
    https://raw.githubusercontent.com/openai/codex/rust-v0.163.0/scripts/install/install.sh --output "$file"
if command -v sha256sum >/dev/null 2>&1; then
    digest=$(sha256sum "$file")
else
    digest=$(shasum -a 256 "$file")
fi
[ "${digest%% *}" = 150e3cf675682efeaac115aa3747add3f27887896d04ce6d0b56478d8b428bf6 ]
CODEX_NON_INTERACTIVE=1 /bin/sh "$file" --release 0.163.0
"#;
    codex_command(PathBuf::from("/bin/sh"), data_dir)
        .arg("-c")
        .arg(SCRIPT)
        .arg("hanasu-codex-install")
        .arg(curl)
        .env_remove("CODEX_INSTALL_DAEMON_ONLY")
        .env_remove("CODEX_INSTALL_DEFER_SELECTION")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|_| "Couldn't start OpenAI’s Codex installer. Open the install guide instead.")
}

pub fn sign_in(data_dir: &Path, path: Option<&str>) -> Result<Child, SetupError> {
    let executable = find_executable(data_dir, path)?;
    let mut command = codex_command(executable, data_dir);
    command.arg("login");
    #[cfg(windows)]
    command.creation_flags(CREATE_NEW_CONSOLE);
    #[cfg(not(windows))]
    command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command
        .spawn()
        .map_err(|_| "Couldn't open Codex. Check the executable in Settings and try again.")?)
}

pub fn stop(child: &mut Child) {
    #[cfg(not(windows))]
    if let Ok(pid) = i32::try_from(child.id()) {
        // Each Unix helper gets its own process group (including an npm wrapper's child).
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn codex_command(executable: PathBuf, data_dir: &Path) -> Command {
    // Start outside the launch directory so project config does not affect sign-in.
    let mut command = Command::new(&executable);
    command
        .current_dir(data_dir)
        .env_remove("CODEX_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_REFRESH_TOKEN_URL_OVERRIDE");
    #[cfg(not(windows))]
    {
        // GUI launches often omit version-manager bins. An npm Codex script
        // needs the node next to it, and Linux uses xdg-open for browser sign-in.
        let mut paths = executable
            .parent()
            .into_iter()
            .map(Path::to_path_buf)
            .collect::<Vec<_>>();
        paths.extend(search_dirs());
        if let Ok(path) = std::env::join_paths(paths) {
            command.env("PATH", path);
        }
    }
    command
}

pub struct AppServer {
    child: Child,
    input: ChildStdin,
    output: Receiver<Zeroizing<Vec<u8>>>,
    next_id: u32,
}

impl AppServer {
    pub fn start(data_dir: &Path, path: Option<&str>) -> Result<Self, SetupError> {
        let executable = find_executable(data_dir, path)?;
        let mut command = codex_command(executable, data_dir);
        command
            .args(["app-server", "--listen", "stdio://"])
            .env("CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        #[cfg(not(windows))]
        command.process_group(0);
        let mut child = command
            .spawn()
            .map_err(|_| "Couldn't start Codex. Check its path in Setup.")?;

        let input = child.stdin.take().expect("Codex stdin is piped");
        let mut stdout = child.stdout.take().expect("Codex stdout is piped");
        let (send, output) = mpsc::sync_channel(16);
        let mut server = Self {
            child,
            input,
            output,
            next_id: 0,
        };
        std::thread::Builder::new()
            .name("codex-stdio".into())
            .spawn(move || {
                forward_replies(&mut stdout, send);
            })
            .map_err(|_| "Couldn't read replies from Codex.")?;

        server.request::<Value>(
            "initialize",
            json!({
                "clientInfo": {"name": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION")},
                "capabilities": {"experimentalApi": true}
            }),
        )?;
        server.write(&json!({"method": "initialized"}))?;
        Ok(server)
    }

    pub fn credentials(&mut self, refresh: bool) -> Result<Credentials, SetupError> {
        self.checked_credentials(refresh)
            .map(|(credentials, _)| credentials)
    }

    fn checked_credentials(
        &mut self,
        refresh: bool,
    ) -> Result<(Credentials, Option<String>), SetupError> {
        // Check routing before requesting a token and again before using it.
        let (workspace_id, _) = self.account()?;
        let auth: Auth = self.request(
            "getAuthStatus",
            json!({"includeToken": true, "refreshToken": refresh}),
        )?;
        let token = auth.auth_token;
        let Some(token) = token
            .filter(|token| auth.auth_method.as_deref() == Some("chatgpt") && valid_header(token))
        else {
            return Err(SetupError::SignInRequired);
        };
        let (current_workspace, email) = self.account()?;
        if current_workspace != workspace_id {
            return Err("The ChatGPT workspace changed. Try again.".into());
        }
        Ok((
            Credentials {
                token,
                workspace_id,
            },
            email,
        ))
    }

    fn account(&mut self) -> Result<(String, Option<String>), SetupError> {
        let account: Account = self.request("account/read", json!({"refreshToken": false}))?;
        validate_workspace(account)
    }

    fn request<T: serde::de::DeserializeOwned>(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<T, &'static str> {
        self.next_id += 1;
        let id = self.next_id;
        let mut request = json!({"id": id, "method": method});
        if !params.is_null() {
            request["params"] = params;
        }
        self.write(&request)?;
        let until = Instant::now() + RPC_TIMEOUT;
        loop {
            let line = self
                .output
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .map_err(|error| match error {
                    mpsc::RecvTimeoutError::Timeout => {
                        "Codex sign-in check timed out. Check your connection and try again."
                    }
                    mpsc::RecvTimeoutError::Disconnected => {
                        "Codex closed unexpectedly. Check that it's installed and try again."
                    }
                })?;
            let message: Reply<'_> =
                serde_json::from_slice(&line).map_err(|_| "Codex returned an invalid reply.")?;
            if message.id != Some(id) {
                continue;
            }
            if let Some(error) = message.error {
                return Err(if error.code == -32601 {
                    "This version of Codex doesn't support the account action Hanasu requested."
                } else if method == "account/read" {
                    "Codex couldn't resolve your ChatGPT workspace. Check your sign-in and try again."
                } else if method == "account/logout" {
                    "Codex couldn't complete the sign-out. Try again."
                } else {
                    "Codex couldn't check your ChatGPT sign-in. Try codex login again."
                });
            }
            let result = message.result.ok_or("Codex did not return a result.")?;
            return serde_json::from_str(result.get())
                .map_err(|_| "Codex returned an unsupported reply.");
        }
    }

    fn write(&mut self, message: &Value) -> Result<(), &'static str> {
        serde_json::to_writer(&mut self.input, message)
            .map_err(|_| "Couldn't send a request to Codex.")?;
        self.input
            .write_all(b"\n")
            .and_then(|()| self.input.flush())
            .map_err(|_| "Couldn't send a request to Codex.")
    }
}

impl Drop for AppServer {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            stop(&mut self.child);
        }
    }
}

fn forward_replies(reader: &mut impl Read, send: mpsc::SyncSender<Zeroizing<Vec<u8>>>) {
    let mut chunk = Zeroizing::new([0_u8; 8192]);
    let mut line = Zeroizing::new(Vec::new());
    while let Ok(count) = reader.read(chunk.as_mut()) {
        if count == 0 {
            break;
        }
        for part in chunk[..count].split_inclusive(|&byte| byte == b'\n') {
            if line.len() + part.len() > MAX_MESSAGE {
                return;
            }
            line.extend_from_slice(part);
            if part.ends_with(b"\n") && send.send(std::mem::take(&mut line)).is_err() {
                return;
            }
        }
    }
}

#[cfg(windows)]
pub fn explicit_executable(input: &str) -> Result<String, &'static str> {
    let input = input.trim().trim_matches('"');
    let path = Path::new(input);
    if path.is_absolute()
        && input.len() <= 2048
        && !input.chars().any(char::is_control)
        && path
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("codex.exe"))
        && path.is_file()
    {
        return Ok(input.into());
    }
    Err("Enter the full path to an installed codex.exe, or leave it blank for automatic discovery.")
}

#[cfg(windows)]
fn find_executable(data_dir: &Path, path: Option<&str>) -> Result<PathBuf, SetupError> {
    if let Some(path) = path {
        return Ok(PathBuf::from(explicit_executable(path)?));
    }
    let path_dirs = std::env::var_os("PATH").unwrap_or_default();
    for directory in std::env::split_paths(&path_dirs) {
        if !directory.is_absolute()
            || directory
                .components()
                .any(|component| component == Component::ParentDir)
        {
            continue;
        }
        let executable = directory.join("codex.exe");
        if executable.is_file() {
            return Ok(executable);
        }
        if (directory.join("codex.cmd").is_file() || directory.join("codex.ps1").is_file())
            && let Some(executable) = npm_executable(&directory)
        {
            return Ok(executable);
        }
    }
    // These locations also work immediately after installation, before the app's PATH is refreshed.
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let machine = std::env::var_os("ProgramFiles").map(PathBuf::from);
    [
        local
            .as_ref()
            .map(|dir| dir.join(r"Programs\OpenAI\Codex\bin\codex.exe")),
        local
            .as_ref()
            .map(|dir| dir.join(r"Microsoft\WinGet\Links\codex.exe")),
        machine.map(|dir| dir.join(r"WinGet\Links\codex.exe")),
        std::env::var_os("APPDATA").and_then(|dir| npm_executable(&PathBuf::from(dir).join("npm"))),
        Some(managed_executable(data_dir)),
    ]
    .into_iter()
    .flatten()
    .find(|path| path.is_absolute() && path.is_file())
    .ok_or(SetupError::NotInstalled)
}

#[cfg(windows)]
fn npm_executable(directory: &Path) -> Option<PathBuf> {
    let modules = directory.join("node_modules").join("@openai");
    let package = modules.join("codex");
    let modules = [package.join("node_modules").join("@openai"), modules];
    #[cfg(target_arch = "aarch64")]
    let architectures = ["arm64", "x64"];
    #[cfg(not(target_arch = "aarch64"))]
    let architectures = ["x64"];
    for arch in architectures {
        let triple = if arch == "arm64" {
            "aarch64-pc-windows-msvc"
        } else {
            "x86_64-pc-windows-msvc"
        };
        let mut vendors = modules
            .iter()
            .map(|root| root.join(format!("codex-win32-{arch}")).join("vendor"))
            .collect::<Vec<_>>();
        vendors.push(package.join("vendor"));
        for vendor in vendors {
            let target = vendor.join(triple);
            for bin in ["bin", "codex"] {
                let executable = target.join(bin).join("codex.exe");
                if executable.is_file() {
                    return Some(executable);
                }
            }
        }
    }
    None
}

#[cfg(not(windows))]
pub fn explicit_executable(input: &str) -> Result<String, &'static str> {
    let input = input.trim().trim_matches('"');
    let path = Path::new(input);
    if path.is_absolute()
        && input.len() <= 2048
        && !input.chars().any(char::is_control)
        && path.file_name().is_some_and(|name| name == "codex")
        && is_executable(path)
    {
        return Ok(input.into());
    }
    Err("Enter the full path to the codex executable, or leave it blank for automatic discovery.")
}

#[cfg(not(windows))]
fn is_executable(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(windows))]
fn search_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = std::env::split_paths(&path)
        .filter(|path| {
            path.is_absolute() && !path.components().any(|part| part == Component::ParentDir)
        })
        .collect();
    if let Some(home) = dirs::home_dir() {
        dirs.extend([
            home.join(".local/bin"),
            home.join(".npm-global/bin"),
            home.join(".bun/bin"),
            home.join(".volta/bin"),
        ]);
    }
    dirs.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    dirs
}

#[cfg(not(windows))]
fn shell_program(name: &str) -> Option<PathBuf> {
    search_dirs()
        .into_iter()
        .map(|dir| dir.join(name))
        .find(|path| is_executable(path))
}

#[cfg(not(windows))]
fn find_executable(_data_dir: &Path, path: Option<&str>) -> Result<PathBuf, SetupError> {
    if let Some(path) = path {
        return Ok(PathBuf::from(explicit_executable(path)?));
    }
    if let Some(path) = shell_program("codex") {
        return Ok(path);
    }
    let home = dirs::home_dir().ok_or(SetupError::NotInstalled)?;
    for manager in [
        home.join(".nvm/versions/node"),
        home.join(".local/share/mise/installs/node"),
    ] {
        if let Ok(versions) = manager.read_dir() {
            let mut bins: Vec<_> = versions
                .flatten()
                .map(|entry| entry.path().join("bin/codex"))
                .filter(|path| is_executable(path))
                .collect();
            bins.sort_by_key(|path| {
                path.ancestors()
                    .nth(2)
                    .and_then(Path::file_name)
                    .and_then(|name| name.to_str())
                    .map(|name| {
                        name.trim_start_matches('v')
                            .split('.')
                            .take(3)
                            .map(|part| part.parse::<u32>().unwrap_or_default())
                            .collect::<Vec<_>>()
                    })
            });
            if let Some(path) = bins.pop() {
                return Ok(path);
            }
        }
    }
    Err(SetupError::NotInstalled)
}

fn valid_header(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_graphic())
}

fn validate_workspace(account: Account) -> Result<(String, Option<String>), SetupError> {
    let identity = account
        .account
        .filter(|identity| identity.kind == "chatgpt")
        .ok_or(SetupError::SignInRequired)?;
    let route = account
        .workspace_routing
        .ok_or(SetupError::SignInRequired)?;
    if route.backend_origin != ORIGIN || route.account_routing_override != "NO_CONSTRAINT" {
        return Err(
            "This Codex workspace needs a different route. Check your CLI settings or use an OpenAI-compatible endpoint.".into(),
        );
    }
    if !valid_header(&route.chatgpt_account_id) {
        return Err(
            "Codex did not return a valid ChatGPT workspace ID. Try signing in again.".into(),
        );
    }
    Ok((
        route.chatgpt_account_id,
        identity.email.filter(|email| !email.trim().is_empty()),
    ))
}

#[derive(Deserialize)]
struct Reply<'a> {
    // Other messages on the pipe can be server-initiated requests with string IDs.
    #[serde(default, deserialize_with = "numeric_id")]
    id: Option<u32>,
    #[serde(borrow)]
    result: Option<&'a serde_json::value::RawValue>,
    error: Option<RpcError>,
}

fn numeric_id<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
    <Option<&serde_json::value::RawValue>>::deserialize(deserializer)
        .map(|value| value.and_then(|value| value.get().parse().ok()))
}

#[derive(Deserialize)]
struct RpcError {
    code: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Auth {
    auth_method: Option<String>,
    #[serde(default, deserialize_with = "secret_string")]
    auth_token: Option<Zeroizing<String>>,
}

fn secret_string<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Zeroizing<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(|value| value.map(Zeroizing::new))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    account: Option<AccountType>,
    workspace_routing: Option<Workspace>,
}

#[derive(Deserialize)]
struct AccountType {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    email: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Workspace {
    chatgpt_account_id: String,
    backend_origin: String,
    account_routing_override: String,
}
