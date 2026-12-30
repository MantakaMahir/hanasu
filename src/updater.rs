use reqwest::blocking::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
#[cfg(target_os = "linux")]
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;
#[cfg(not(target_os = "macos"))]
use std::process::Command;
use std::time::Duration;

const API: &str = "https://api.github.com/repos/MantakaMahir/hanasu/releases?per_page=20";
const RELEASE_FEED: &str = "https://hanasu.gotiq.co/updates.json";
const DOWNLOADS: &str = "https://github.com/MantakaMahir/hanasu/releases/download";
const MAX_ASSET: u64 = 100 * 1024 * 1024;
const NETWORK_ERROR: &str = "Couldn't reach GitHub for the update. Try again later.";
const VERIFICATION_ERROR: &str = "The update failed verification. Nothing was installed.";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Package {
    #[cfg(windows)]
    Setup,
    #[cfg(windows)]
    Portable,
    #[cfg(target_os = "linux")]
    Deb,
    /// Downloaded in the browser and put in Applications by hand.
    #[cfg(target_os = "macos")]
    Dmg,
}

impl Package {
    #[cfg(target_os = "macos")]
    pub fn current() -> Option<Self> {
        Some(Self::Dmg)
    }

    #[cfg(not(target_os = "macos"))]
    pub fn current() -> Option<Self> {
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
            use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

            // Packaged installations are updated by their distribution channel.
            let mut length = 0;
            if unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) }
                == ERROR_INSUFFICIENT_BUFFER
            {
                return None;
            }
            let installed = installed_exe().and_then(|path| path.canonicalize().ok());
            Some(if installed.as_ref() == Some(&exe) {
                Self::Setup
            } else {
                Self::Portable
            })
        }
        #[cfg(target_os = "linux")]
        {
            (exe == Path::new("/usr/bin/hanasu-dictation")
                && Path::new("/usr/bin/pkexec").is_file())
            .then_some(Self::Deb)
        }
    }

    /// A copy that stays where it is, so it can start with the computer.
    pub fn is_installed(self) -> bool {
        #[cfg(windows)]
        let portable = self == Self::Portable;
        #[cfg(not(windows))]
        let portable = false;
        !portable
    }

    fn asset(self) -> &'static str {
        match self {
            #[cfg(windows)]
            Self::Setup => "Hanasu-Windows-x64-Setup.exe",
            #[cfg(windows)]
            Self::Portable => "Hanasu-Windows-x64.exe",
            #[cfg(target_os = "linux")]
            Self::Deb if cfg!(target_arch = "aarch64") => "Hanasu-Linux-arm64.deb",
            #[cfg(target_os = "linux")]
            Self::Deb => "Hanasu-Linux-x64.deb",
            #[cfg(target_os = "macos")]
            Self::Dmg => "Hanasu-macOS-arm64.dmg",
        }
    }
}

#[cfg(windows)]
fn installed_exe() -> Option<PathBuf> {
    use crate::settings::wide;
    use std::os::windows::ffi::OsStringExt;
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Registry::*;

    let key = wide(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{604C3403-A48A-467A-9A9F-2CE4A4651E40}_is1",
    );
    let name = wide("InstallLocation");
    let mut buffer = [0_u16; 32768];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let end = buffer.iter().position(|&unit| unit == 0)?;
    (result == 0 && end > 0)
        .then(|| PathBuf::from(std::ffi::OsString::from_wide(&buffer[..end])).join("Hanasu.exe"))
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone)]
pub struct Update {
    pub tag: String,
    package: Package,
    size: u64,
    digest: String,
}

fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.');
    let mut result = [0; 3];
    for number in &mut result {
        let part = parts.next()?;
        *number = part.parse().ok()?;
        if part != number.to_string() {
            return None;
        }
    }
    parts.next().is_none().then_some(result)
}

fn select(releases: Vec<Release>, current: [u32; 3], package: Package) -> Option<Update> {
    releases
        .into_iter()
        .filter_map(|release| {
            let release_version = version(release.tag_name.strip_prefix('v')?)?;
            if release.draft || release_version <= current {
                return None;
            }
            let asset = release
                .assets
                .into_iter()
                .find(|asset| asset.name == package.asset() && asset.state == "uploaded")?;
            let digest = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
            if asset.size == 0
                || asset.size > MAX_ASSET
                || digest.len() != 64
                || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return None;
            }
            Some((
                release_version,
                Update {
                    tag: release.tag_name,
                    package,
                    size: asset.size,
                    digest,
                },
            ))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, update)| update)
}

fn client() -> Result<Client, &'static str> {
    Client::builder()
        .user_agent(concat!("Hanasu/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|_| NETWORK_ERROR)
}

pub fn check(package: Package) -> Result<Option<Update>, &'static str> {
    let client = client()?;
    let releases = fetch_releases(&client, API)
        .or_else(|github_error| fetch_releases(&client, RELEASE_FEED).map_err(|_| github_error))?;
    let current = version(env!("CARGO_PKG_VERSION"))
        .ok_or("This build has an unsupported version number.")?;
    let newer_release_exists = releases.iter().any(|release| {
        !release.draft
            && release
                .tag_name
                .strip_prefix('v')
                .and_then(version)
                .is_some_and(|version| version > current)
    });
    let update = select(releases, current, package);
    if update.is_none() && newer_release_exists {
        return Err(
            "A newer Hanasu release exists, but its verified package isn't available yet. Try again later.",
        );
    }
    Ok(update)
}

fn fetch_releases(client: &Client, url: &str) -> Result<Vec<Release>, &'static str> {
    let response = client
        .get(url)
        .timeout(Duration::from_secs(12))
        .send()
        .map_err(|_| NETWORK_ERROR)?;
    if response.status().as_u16() == 429
        || response
            .headers()
            .get("x-ratelimit-remaining")
            .is_some_and(|value| value == "0")
            && response.status().as_u16() == 403
    {
        return Err("GitHub is rate-limiting update checks. Try again later.");
    }
    let response = response.error_for_status().map_err(|_| NETWORK_ERROR)?;
    let mut body = Vec::new();
    response
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut body)
        .map_err(|_| NETWORK_ERROR)?;
    if body.len() > 2 * 1024 * 1024 {
        return Err("GitHub returned too much release information.");
    }
    serde_json::from_slice(&body)
        .map_err(|_| "The update server returned invalid release information.")
}

#[cfg_attr(target_os = "macos", expect(dead_code))]
pub struct Download {
    directory: tempfile::TempDir,
    package: Package,
}

impl Update {
    pub fn url(&self) -> String {
        format!("{DOWNLOADS}/{}/{}", self.tag, self.package.asset())
    }

    pub fn download(&self) -> Result<Download, &'static str> {
        let directory = tempfile::Builder::new()
            .prefix("hanasu-update-")
            .tempdir()
            .map_err(|_| "Couldn't create a temporary update folder.")?;
        let mut file = std::fs::File::create(directory.path().join(self.package.asset()))
            .map_err(|_| "Couldn't save the update.")?;
        let response = client()?
            .get(self.url())
            .send()
            .and_then(|response| response.error_for_status())
            .map_err(|_| NETWORK_ERROR)?;
        self.write_verified(response, &mut file)?;
        file.sync_all().map_err(|_| "Couldn't save the update.")?;
        Ok(Download {
            directory,
            package: self.package,
        })
    }

    fn write_verified(
        &self,
        response: impl Read,
        mut file: impl Write,
    ) -> Result<(), &'static str> {
        let mut response = response.take(self.size);
        let mut hash = Sha256::new();
        let mut buffer = [0; 32768];
        while response.limit() != 0 {
            let count = response.read(&mut buffer).map_err(|_| NETWORK_ERROR)?;
            if count == 0 {
                return Err(VERIFICATION_ERROR);
            }
            hash.update(&buffer[..count]);
            file.write_all(&buffer[..count])
                .map_err(|_| "Couldn't save the update.")?;
        }
        if response
            .into_inner()
            .read(&mut buffer[..1])
            .map_err(|_| NETWORK_ERROR)?
            != 0
        {
            return Err(VERIFICATION_ERROR);
        }
        let mut digest = String::with_capacity(64);
        for byte in hash.finalize() {
            use std::fmt::Write;
            let _ = write!(digest, "{byte:02x}");
        }
        if digest != self.digest {
            return Err(VERIFICATION_ERROR);
        }
        Ok(())
    }
}

impl Download {
    #[cfg(target_os = "linux")]
    pub fn install(self) -> Result<(), &'static str> {
        let path = self.directory.path().join(self.package.asset());
        let status = Command::new("/usr/bin/pkexec")
            .args([
                "--disable-internal-agent",
                "/usr/bin/apt-get",
                "install",
                "--yes",
                "--no-remove",
            ])
            .arg(path)
            .status()
            .map_err(|_| "Couldn't open Ubuntu's update authorization prompt.")?;
        match status.code() {
            Some(0) => Ok(()),
            Some(126) => Err("Update authorization was cancelled."),
            _ => Err("Ubuntu couldn't install the update. Check system permissions and try again."),
        }
    }

    #[cfg(windows)]
    pub fn launch(self) -> Result<(), &'static str> {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

        let exe = std::env::current_exe().map_err(|_| "Couldn't locate Hanasu for the update.")?;
        let shell = PathBuf::from(
            std::env::var_os("SystemRoot").ok_or("Couldn't find Windows PowerShell.")?,
        )
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        Command::new(shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", WINDOWS_INSTALL])
            .env("HANASU_RUNNING_PID", std::process::id().to_string())
            .env("HANASU_RUNNING_EXE", exe)
            .env("HANASU_UPDATE_DIR", self.directory.path())
            .env("HANASU_UPDATE_ASSET", self.package.asset())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|_| "Couldn't start the Windows update.")?;
        // The waiting helper owns cleanup once it starts.
        let _ = self.directory.keep();
        Ok(())
    }
}

#[cfg(windows)]
const WINDOWS_INSTALL: &str = r#"
$ErrorActionPreference = 'Stop'
$exe = $env:HANASU_RUNNING_EXE
$folder = $env:HANASU_UPDATE_DIR
$asset = Join-Path $folder $env:HANASU_UPDATE_ASSET
$staged = $null
try {
    $parent = Get-Process -Id ([int]$env:HANASU_RUNNING_PID) -ErrorAction SilentlyContinue
    if ($parent -and $parent.Path -eq $exe -and !$parent.WaitForExit(30000)) {
        throw 'Hanasu did not close in time.'
    }
    if ($env:HANASU_UPDATE_ASSET -eq 'Hanasu-Windows-x64-Setup.exe') {
        $result = Start-Process -FilePath $asset -ArgumentList '/SILENT /NORESTART /RESTARTEXITCODE=3010 /NOCLOSEAPPLICATIONS' -Wait -PassThru
        if ($result.ExitCode -eq 3010) { throw 'Restart Windows to finish the update.' }
        if ($result.ExitCode -ne 0) { throw 'Hanasu Setup could not install the update.' }
    } else {
        $staged = Join-Path ([IO.Path]::GetDirectoryName($exe)) ([Guid]::NewGuid().ToString() + '.tmp')
        [IO.File]::Copy($asset, $staged)
        [IO.File]::Replace($staged, $exe, [NullString]::Value)
    }
    Start-Process -FilePath $exe
} catch {
    Add-Type -AssemblyName System.Windows.Forms
    [void][Windows.Forms.MessageBox]::Show($_.Exception.Message, 'Hanasu update')
    if (Test-Path -LiteralPath $exe) { Start-Process -FilePath $exe }
} finally {
    if ($staged) { Remove-Item -LiteralPath $staged -ErrorAction SilentlyContinue }
    Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_the_exact_package_bytes_before_installation() {
        #[cfg(windows)]
        let package = Package::Portable;
        #[cfg(target_os = "linux")]
        let package = Package::Deb;
        #[cfg(target_os = "macos")]
        let package = Package::Dmg;
        let update = Update {
            tag: "v0.4.5".into(),
            package,
            size: 3,
            digest: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        let mut file = Vec::new();
        assert_eq!(update.write_verified(&b"abc"[..], &mut file), Ok(()));
        assert_eq!(file, b"abc");
        for invalid in [b"ab".as_slice(), b"abcd", b"abd"] {
            assert_eq!(
                update.write_verified(invalid, std::io::sink()),
                Err(VERIFICATION_ERROR)
            );
        }
    }

    #[test]
    fn chooses_the_newest_verified_package_without_downgrading() {
        #[cfg(windows)]
        let package = Package::Setup;
        #[cfg(target_os = "linux")]
        let package = Package::Deb;
        #[cfg(target_os = "macos")]
        let package = Package::Dmg;
        let release = |tag: &str, draft, name: &str, verified| Release {
            tag_name: tag.into(),
            draft,
            assets: vec![Asset {
                name: name.into(),
                state: "uploaded".into(),
                size: 100,
                digest: if verified {
                    Some(format!("sha256:{}", "a".repeat(64)))
                } else {
                    None
                },
            }],
        };
        let releases = vec![
            release("v1.0.0", true, package.asset(), true),
            release("v0.4.20", false, "wrong-package", true),
            release("v0.4.11", false, package.asset(), false),
            release("v0.4.10", false, package.asset(), true),
            release("v0.4.9", false, package.asset(), true),
        ];
        let update = select(releases, [0, 4, 9], package).unwrap();
        assert_eq!(update.tag, "v0.4.10");
        assert!(
            select(
                vec![release("v0.4.9", false, package.asset(), true)],
                [0, 4, 9],
                package
            )
            .is_none()
        );
    }
}
