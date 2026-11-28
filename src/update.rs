//! GitHub release checks and in-place updates.
//!
//! The update itself is applied by the newly downloaded executable: the old
//! process starts it with `--apply-update <current exe>`, exits, and the helper
//! replaces the executable once Windows releases it, then relaunches it.

use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::Duration;

use eframe::egui;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::model::store;

const RELEASE_API: &str = "https://api.github.com/repos/kxngdzn/lk67-studio/releases/latest";
const USER_AGENT: &str = concat!("LK67-Studio/", env!("CARGO_PKG_VERSION"));
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(600);
const ASSET_SUFFIX: &str = "-windows-x64.exe";

/// A release version, compared numerically (`0.10.0` is newer than `0.9.0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let raw = raw
            .strip_prefix('v')
            .or_else(|| raw.strip_prefix('V'))
            .unwrap_or(raw);
        let core = raw.split(['-', '+']).next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
        })
    }

    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version is semver")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A newer release and the verified Windows executable for it.
#[derive(Clone, Debug)]
pub struct ReleaseInfo {
    pub version: Version,
    pub asset_name: String,
    pub size: u64,
    download_url: String,
    digest: String,
}

/// Result of one release lookup.
#[derive(Clone, Debug)]
pub struct CheckResult {
    pub latest: Version,
    pub update: Option<ReleaseInfo>,
}

/// What the Settings page should show.
#[derive(Clone, Debug)]
pub enum Phase {
    Idle,
    Checking,
    UpToDate {
        latest: Version,
    },
    Available {
        version: Version,
    },
    Downloading {
        version: Version,
        downloaded: u64,
        total: u64,
    },
    Ready {
        version: Version,
    },
    Installing,
    Failed {
        message: String,
    },
}

enum Event {
    Checked {
        result: Result<CheckResult, String>,
        manual: bool,
    },
    Progress {
        version: Version,
        downloaded: u64,
        total: u64,
    },
    Downloaded {
        result: Result<PathBuf, String>,
    },
}

pub struct Updater {
    phase: Phase,
    available: Option<ReleaseInfo>,
    downloaded: Option<PathBuf>,
    rx: Option<Receiver<Event>>,
    notice: Option<String>,
}

impl Default for Updater {
    fn default() -> Self {
        Updater {
            phase: Phase::Idle,
            available: None,
            downloaded: None,
            rx: None,
            notice: None,
        }
    }
}

impl Updater {
    pub fn new() -> Self {
        clean_update_cache();
        Updater::default()
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn available_version(&self) -> Option<Version> {
        self.available.as_ref().map(|release| release.version)
    }

    pub fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Checking | Phase::Downloading { .. } | Phase::Installing
        )
    }

    /// Look up the latest release. `manual` controls whether the result is
    /// toasted in the status bar; automatic launch checks stay quiet.
    pub fn check_for_updates(&mut self, ctx: egui::Context, manual: bool) {
        if self.busy() {
            return;
        }
        self.phase = Phase::Checking;
        self.available = None;
        self.downloaded = None;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let spawned = std::thread::Builder::new()
            .name("lk67-update-check".into())
            .spawn(move || {
                let result = fetch_latest();
                let _ = tx.send(Event::Checked { result, manual });
                ctx.request_repaint();
            });
        if let Err(err) = spawned {
            self.rx = None;
            self.phase = Phase::Failed {
                message: format!("Could not start the update check: {err}"),
            };
            if manual {
                self.notice = Some("Could not start the update check".into());
            }
        }
    }

    /// Download and verify the available release on a worker thread.
    pub fn download(&mut self, ctx: egui::Context) {
        if self.busy() {
            return;
        }
        let Some(release) = self.available.clone() else {
            self.notice = Some("Check for updates before downloading".into());
            return;
        };
        self.phase = Phase::Downloading {
            version: release.version,
            downloaded: 0,
            total: release.size,
        };
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let spawned = std::thread::Builder::new()
            .name("lk67-update-download".into())
            .spawn(move || {
                let result = download_release(&release, &tx, &ctx);
                let _ = tx.send(Event::Downloaded { result });
                ctx.request_repaint();
            });
        if let Err(err) = spawned {
            self.rx = None;
            self.phase = Phase::Failed {
                message: format!("Could not start the update download: {err}"),
            };
            self.notice = Some("Could not start the update download".into());
        }
    }

    /// Start the downloaded executable as the replacement helper. The caller
    /// must close the app after this returns `Ok`.
    pub fn install(&mut self) -> Result<(), String> {
        if cfg!(debug_assertions) {
            return Err(
                "OTA installation is only available in release builds; run the release executable"
                    .into(),
            );
        }
        if !matches!(self.phase, Phase::Ready { .. }) {
            return Err("No verified update is ready to install".into());
        }
        let source = self
            .downloaded
            .clone()
            .ok_or_else(|| "The downloaded update file is missing".to_string())?;
        let target = std::env::current_exe()
            .map_err(|err| format!("Could not locate the running executable: {err}"))?;
        spawn_update_helper(&source, &target)?;
        self.phase = Phase::Installing;
        Ok(())
    }

    /// Process worker events. Repainting is requested by the worker itself.
    pub fn poll(&mut self) {
        loop {
            let event = match self.rx.as_ref() {
                Some(rx) => rx.try_recv(),
                None => break,
            };
            match event {
                Ok(Event::Checked { result, manual }) => {
                    self.rx = None;
                    match result {
                        Ok(check) => {
                            if let Some(update) = check.update {
                                self.available = Some(update.clone());
                                self.phase = Phase::Available {
                                    version: update.version,
                                };
                                self.notice = Some(format!(
                                    "LK67 Studio {} is available (running {})",
                                    update.version,
                                    Version::current()
                                ));
                            } else {
                                self.available = None;
                                self.downloaded = None;
                                self.phase = Phase::UpToDate {
                                    latest: check.latest,
                                };
                                if manual {
                                    self.notice = Some(format!(
                                        "LK67 Studio is up to date (latest release {})",
                                        check.latest
                                    ));
                                }
                            }
                        }
                        Err(message) => {
                            self.phase = Phase::Failed {
                                message: message.clone(),
                            };
                            if manual {
                                self.notice = Some(message);
                            }
                        }
                    }
                }
                Ok(Event::Progress {
                    version,
                    downloaded,
                    total,
                }) => {
                    if let Phase::Downloading {
                        version: current, ..
                    } = self.phase
                        && current == version
                    {
                        self.phase = Phase::Downloading {
                            version,
                            downloaded,
                            total,
                        };
                    }
                }
                Ok(Event::Downloaded { result }) => {
                    self.rx = None;
                    match result {
                        Ok(path) => {
                            if let Some(release) = &self.available {
                                self.downloaded = Some(path);
                                self.phase = Phase::Ready {
                                    version: release.version,
                                };
                                self.notice = Some(format!(
                                    "Update {} downloaded and verified; restart to install",
                                    release.version
                                ));
                            }
                        }
                        Err(message) => {
                            self.phase = Phase::Failed { message };
                            self.notice = Some("Update download failed".into());
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.rx = None;
                    self.phase = Phase::Failed {
                        message: "The update worker stopped unexpectedly".into(),
                    };
                    break;
                }
            }
        }
    }

    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }
}

fn fetch_latest() -> Result<CheckResult, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(CHECK_TIMEOUT))
        .build()
        .into();
    let mut response = agent
        .get(RELEASE_API)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| format!("GitHub release check failed: {err}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("Could not read the GitHub release response: {err}"))?;
    let release: ReleaseResponse = serde_json::from_str(&body)
        .map_err(|err| format!("GitHub returned an invalid release response: {err}"))?;
    parse_release(release)
}

/// Public for the `--check-updates` diagnostic.
pub fn check_now() -> Result<CheckResult, String> {
    fetch_latest()
}

fn parse_release(release: ReleaseResponse) -> Result<CheckResult, String> {
    let latest = Version::parse(&release.tag_name).ok_or_else(|| {
        format!(
            "The latest GitHub release has an unrecognised tag: {}",
            release.tag_name
        )
    })?;
    let current = Version::current();
    if latest <= current {
        return Ok(CheckResult {
            latest,
            update: None,
        });
    }
    let asset = select_asset(latest, &release.assets).ok_or_else(|| {
        format!(
            "Release {latest} has no Windows x64 executable named lk67-studio-v{latest}{ASSET_SUFFIX}"
        )
    })?;
    if asset.size == 0 {
        return Err(format!(
            "Release {latest} reports no size for {}",
            asset.name
        ));
    }
    if !asset.browser_download_url.starts_with("https://") {
        return Err("The release download URL is not HTTPS".into());
    }
    let digest = asset
        .digest
        .as_deref()
        .and_then(|value| value.strip_prefix("sha256:"))
        .filter(|value| {
            value.len() == 64 && value.chars().all(|character| character.is_ascii_hexdigit())
        })
        .ok_or_else(|| {
            format!(
                "Release {latest} has no SHA-256 digest for {}; refusing an unverified update",
                asset.name
            )
        })?
        .to_ascii_lowercase();
    Ok(CheckResult {
        latest,
        update: Some(ReleaseInfo {
            version: latest,
            asset_name: asset.name.clone(),
            size: asset.size,
            download_url: asset.browser_download_url.clone(),
            digest,
        }),
    })
}

#[derive(Deserialize)]
struct ReleaseResponse {
    tag_name: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

fn select_asset<'a>(version: Version, assets: &'a [ReleaseAsset]) -> Option<&'a ReleaseAsset> {
    let exact = format!("lk67-studio-v{version}{ASSET_SUFFIX}");
    assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(&exact))
}

fn download_release(
    release: &ReleaseInfo,
    tx: &Sender<Event>,
    ctx: &egui::Context,
) -> Result<PathBuf, String> {
    let directory = store::config_dir().join("updates");
    fs::create_dir_all(&directory)
        .map_err(|err| format!("Could not create {}: {err}", directory.display()))?;
    let target = directory.join(&release.asset_name);
    let temporary = target.with_extension("exe.part");
    let _ = fs::remove_file(&temporary);

    let result = download_into(release, &temporary, tx, ctx);
    if let Err(err) = result {
        let _ = fs::remove_file(&temporary);
        return Err(err);
    }
    let _ = fs::remove_file(&target);
    fs::rename(&temporary, &target).map_err(|err| {
        let _ = fs::remove_file(&temporary);
        format!("Could not store the downloaded update: {err}")
    })?;
    Ok(target)
}

fn download_into(
    release: &ReleaseInfo,
    destination: &Path,
    tx: &Sender<Event>,
    ctx: &egui::Context,
) -> Result<(), String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .into();
    let mut response = agent
        .get(&release.download_url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|err| format!("Could not download the update from GitHub: {err}"))?;
    let mut file = File::create(destination)
        .map_err(|err| format!("Could not create {}: {err}", destination.display()))?;
    let mut reader = response.body_mut().as_reader();
    let mut hasher = Sha256::new();
    let mut downloaded = 0u64;
    let mut last_report = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|err| format!("Could not read the update download: {err}"))?;
        if read == 0 {
            break;
        }
        downloaded = downloaded.saturating_add(read as u64);
        if downloaded > release.size {
            return Err("The update download is larger than the published asset".into());
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|err| format!("Could not write the update file: {err}"))?;
        if downloaded.saturating_sub(last_report) >= 256 * 1024 || downloaded == release.size {
            last_report = downloaded;
            let _ = tx.send(Event::Progress {
                version: release.version,
                downloaded,
                total: release.size,
            });
            ctx.request_repaint();
        }
    }
    file.flush()
        .map_err(|err| format!("Could not flush the update file: {err}"))?;
    file.sync_all()
        .map_err(|err| format!("Could not finish the update file: {err}"))?;
    if downloaded != release.size {
        return Err(format!(
            "The update download ended at {downloaded} of {} bytes",
            release.size
        ));
    }
    let actual = format!("{:x}", hasher.finalize());
    if actual != release.digest {
        return Err("The update download failed its SHA-256 check".into());
    }
    Ok(())
}

fn clean_update_cache() {
    let directory = store::config_dir().join("updates");
    let Ok(entries) = fs::read_dir(&directory) else {
        return;
    };
    let mut blocked = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.ends_with(".exe") || name.ends_with(".part") || name.ends_with(".pending") {
            let path = entry.path();
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => blocked.push(path),
            }
        }
    }
    if blocked.is_empty() {
        return;
    }
    // The downloaded executable performs the replacement and then relaunches
    // this app. It can still be exiting while the new process starts, so its
    // own flash-backed update file is briefly locked. Retry in the background
    // instead of leaving the 19 MB helper behind or delaying startup.
    let _ = std::thread::Builder::new()
        .name("lk67-update-cleanup".into())
        .spawn(move || {
            for attempt in 0..50 {
                if blocked.is_empty() {
                    break;
                }
                if attempt > 0 {
                    std::thread::sleep(Duration::from_millis(100));
                }
                blocked.retain(|path| match fs::remove_file(path) {
                    Ok(()) => false,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
                    Err(_) => true,
                });
            }
        });
}

/// The internal `--apply-update <path> <pid>` argument used by the downloaded
/// executable to replace the old one after it exits.
pub fn requested_apply_target() -> Option<(PathBuf, u32)> {
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        if argument.to_string_lossy() == "--apply-update" {
            let target = PathBuf::from(arguments.next()?);
            let parent_pid = arguments.next()?.to_string_lossy().parse().ok()?;
            return Some((target, parent_pid));
        }
    }
    None
}

/// Runs inside the downloaded executable. Waits for the old process to exit,
/// copies itself over `target`, then launches the new installation.
pub fn apply_update(target: &Path, parent_pid: u32) -> ! {
    wait_for_process(parent_pid);
    let result = replace_running_executable(target);
    match result {
        Ok(()) => {
            let parent = target.parent().unwrap_or_else(|| Path::new("."));
            if let Err(err) = std::process::Command::new(target)
                .current_dir(parent)
                .spawn()
            {
                log_update_error(&format!(
                    "The update was installed but could not be relaunched: {err}"
                ));
            }
        }
        Err(err) => log_update_error(&err),
    }
    std::process::exit(0);
}

#[cfg(windows)]
fn wait_for_process(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };

    // The parent may already be gone, in which case there is nothing to wait for.
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    if handle.is_null() {
        return;
    }
    unsafe {
        WaitForSingleObject(handle, 30_000);
        CloseHandle(handle);
    }
}

#[cfg(not(windows))]
fn wait_for_process(_pid: u32) {}

fn replace_running_executable(target: &Path) -> Result<(), String> {
    let source = std::env::current_exe()
        .map_err(|err| format!("Could not locate the downloaded update: {err}"))?;
    replace_file(&source, target)
}

/// Stage next to the target and atomically rename it into place. The retry loop
/// covers the short period after the old process asks to close but Windows still
/// holds its executable image.
fn replace_file(source: &Path, target: &Path) -> Result<(), String> {
    if source == target {
        return Err("The update source and target are the same file".into());
    }
    let directory = target
        .parent()
        .ok_or_else(|| "The running executable has no parent folder".to_string())?;
    let file_name = target
        .file_name()
        .ok_or_else(|| "The running executable has no file name".to_string())?;
    // Copy next to the target first so the replacement is a same-volume rename,
    // never a half-written executable.
    let pending = directory.join(format!(".{}.pending", file_name.to_string_lossy()));
    fs::copy(source, &pending).map_err(|err| {
        format!(
            "Could not stage the update in {}: {err}",
            directory.display()
        )
    })?;
    for attempt in 0..240 {
        match fs::rename(&pending, target) {
            Ok(()) => return Ok(()),
            Err(err) if attempt + 1 == 240 => {
                let _ = fs::remove_file(&pending);
                return Err(format!(
                    "Windows kept the old executable locked; the update was not installed: {err}"
                ));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    unreachable!()
}

fn log_update_error(message: &str) {
    let directory = store::config_dir();
    let _ = fs::create_dir_all(&directory);
    let path = directory.join("update.log");
    let _ = fs::write(
        &path,
        format!("{message}\n\nVersion: {}\n", Version::current()),
    );
    show_update_error(&format!(
        "{message}\n\nThe update log was written to {}",
        path.display()
    ));
}

#[cfg(windows)]
fn show_update_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};

    let text: Vec<u16> = message.encode_utf16().chain([0]).collect();
    let title: Vec<u16> = "LK67 Studio update".encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn show_update_error(_message: &str) {}

#[cfg(windows)]
fn spawn_update_helper(source: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if !source.is_file() {
        return Err("The downloaded update file is missing".into());
    }
    let directory = target
        .parent()
        .ok_or_else(|| "The running executable has no parent folder".to_string())?;
    // Make sure the directory is writable before the app exits.
    let probe = directory.join(format!(".lk67-studio-write-{}.tmp", std::process::id()));
    match File::create(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
        }
        Err(err) => {
            return Err(format!(
                "The app folder {} is not writable ({err}); move LK67 Studio to a writable folder to use OTA updates",
                directory.display()
            ));
        }
    }
    Command::new(source)
        .arg("--apply-update")
        .arg(target)
        .arg(std::process::id().to_string())
        .current_dir(source.parent().unwrap_or_else(|| Path::new(".")))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("Could not start the update helper: {err}"))
}

#[cfg(not(windows))]
fn spawn_update_helper(_source: &Path, _target: &Path) -> Result<(), String> {
    Err("OTA updates are only supported on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_response(tag: &str, digest: Option<&str>) -> ReleaseResponse {
        let name = match Version::parse(tag) {
            Some(version) => format!("lk67-studio-v{version}{ASSET_SUFFIX}"),
            None => "lk67-studio-nightly.exe".into(),
        };
        ReleaseResponse {
            tag_name: tag.into(),
            assets: vec![ReleaseAsset {
                name,
                browser_download_url: "https://github.com/example/release.exe".into(),
                size: 1024,
                digest: digest.map(str::to_string),
            }],
        }
    }

    #[test]
    fn versions_parse_and_order_numerically() {
        assert_eq!(
            Version::parse("v0.10.2").unwrap(),
            Version {
                major: 0,
                minor: 10,
                patch: 2
            }
        );
        assert!(Version::parse("v0.9.9").unwrap() < Version::parse("0.10.0").unwrap());
        assert!(Version::parse("v1.2").is_none());
        assert!(Version::parse("nightly").is_none());
    }

    #[test]
    fn newer_release_selects_the_windows_asset() {
        let digest = "a".repeat(64);
        let result = parse_release(release_response(
            "v99.0.0",
            Some(&format!("sha256:{digest}")),
        ))
        .unwrap();
        let update = result.update.expect("newer release should update");
        assert_eq!(update.version.major, 99);
        assert_eq!(update.asset_name, "lk67-studio-v99.0.0-windows-x64.exe");
        assert_eq!(update.digest, digest);
    }

    #[test]
    fn old_or_unrecognised_releases_do_not_update() {
        let result = parse_release(release_response("v0.0.1", None)).unwrap();
        assert!(result.update.is_none());
        let err = parse_release(release_response("nightly", None)).unwrap_err();
        assert!(err.contains("unrecognised tag"));
    }

    #[test]
    fn update_requires_a_sha256_digest() {
        let err = parse_release(release_response("v99.0.0", None)).unwrap_err();
        assert!(err.contains("SHA-256"));
    }

    fn serve_once(payload: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        use std::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let headers = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n",
                payload.len()
            );
            stream.write_all(headers.as_bytes()).unwrap();
            stream.write_all(&payload).unwrap();
        });
        (format!("http://{address}/lk67-studio.exe"), server)
    }

    #[test]
    fn download_verifies_the_sha256_digest() {
        let directory = std::env::temp_dir().join(format!(
            "lk67-download-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let payload = b"lk67 update payload".to_vec();
        let (url, server) = serve_once(payload.clone());
        let release = ReleaseInfo {
            version: Version {
                major: 99,
                minor: 0,
                patch: 0,
            },
            asset_name: "lk67-studio-v99.0.0-windows-x64.exe".into(),
            size: payload.len() as u64,
            download_url: url,
            digest: format!("{:x}", Sha256::digest(&payload)),
        };
        let destination = directory.join("update.exe");
        let (tx, _rx) = mpsc::channel();
        let ctx = egui::Context::default();
        download_into(&release, &destination, &tx, &ctx).unwrap();
        assert_eq!(fs::read(&destination).unwrap(), payload);
        server.join().unwrap();

        let (url, server) = serve_once(payload.clone());
        let bad = ReleaseInfo {
            download_url: url,
            digest: "0".repeat(64),
            ..release
        };
        let error = download_into(&bad, &destination, &tx, &ctx).unwrap_err();
        assert!(error.contains("SHA-256"));
        server.join().unwrap();
        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn replacement_swaps_the_target() {
        let directory = std::env::temp_dir().join(format!(
            "lk67-update-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&directory).unwrap();
        let source = directory.join("new.exe");
        let target = directory.join("lk67-studio.exe");
        fs::write(&source, b"new build").unwrap();
        fs::write(&target, b"old build").unwrap();
        replace_file(&source, &target).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new build");
        let _ = fs::remove_dir_all(&directory);
    }
}
