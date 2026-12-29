//! Update check and download via GitHub Releases (WinHTTP, no extra HTTP/TLS crates).

use std::ffi::c_void;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts,
};

pub const UPDATE_REPO: &str = "borncode-app/borncompress";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const UPDATE_HELPER: &str = "BornCompress-update.exe";

/// CLI: install the MSI that follows and reopen the app that follows it on failure.
pub const INSTALL_UPDATE_ARG: &str = "--install-update";
/// GUI: opened by the MSI after an update (see `installer/BornCompress.wxs`).
pub const UPDATED_ARG: &str = "--updated";
/// GUI: opened by the helper after a failed update, followed by the msiexec exit code.
pub const UPDATE_FAILED_ARG: &str = "--update-failed=";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub msi_url: String,
    pub sha256: String,
    pub size: u64,
}

/// The newest release's manifest. A plain download, so it doesn't count toward the API limit of
/// 60 requests an hour per IP address.
fn latest_manifest_url() -> String {
    format!("https://github.com/{UPDATE_REPO}/releases/latest/download/latest.json")
}

pub fn github_latest_release_url() -> String {
    format!("https://api.github.com/repos/{UPDATE_REPO}/releases/latest")
}

/// Star count of the app's repository. The website keeps it, so people who share an IP address
/// don't use up GitHub's limit; GitHub is asked only when the website has no answer.
pub fn fetch_repo_stars() -> Option<u64> {
    fetch_repo_stars_from(
        "https://borncode.app/api/downloads",
        &format!("https://api.github.com/repos/{UPDATE_REPO}"),
    )
}

fn fetch_repo_stars_from(site_url: &str, github_url: &str) -> Option<u64> {
    fetch_count(site_url, "stars").or_else(|| fetch_count(github_url, "stargazers_count"))
}

fn fetch_count(url: &str, field: &str) -> Option<u64> {
    let body = http_get_string(url, 512 * 1024).ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    value.get(field)?.as_u64()
}

/// Writes a count the way GitHub does: `33`, `1.2k`, `15k`.
pub fn format_count(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..10_000 if count % 1_000 >= 100 => {
            format!("{}.{}k", count / 1_000, count % 1_000 / 100)
        }
        _ => format!("{}k", count / 1_000),
    }
}

/// Checks the newest GitHub release once; returns `Some` only when it is newer.
pub fn check_for_update(current_version: &str) -> Option<UpdateInfo> {
    match std::env::var("BORNCOMPRESS_UPDATE_FEED") {
        Ok(manifest_url) => check_for_update_from(&manifest_url, None, current_version),
        Err(_) => check_for_update_from(
            &latest_manifest_url(),
            Some(&github_latest_release_url()),
            current_version,
        ),
    }
}

/// Asks the release API only when the manifest can't be read, such as while a new release is
/// still uploading its files.
fn check_for_update_from(
    manifest_url: &str,
    api_url: Option<&str>,
    current_version: &str,
) -> Option<UpdateInfo> {
    let manifest = http_get_string(manifest_url, 128 * 1024)
        .ok()
        .and_then(|body| parse_manifest(&body));
    match manifest {
        Some(info) => is_newer_version(&info.version, current_version).then_some(info),
        None => check_for_update_from_url(api_url?, current_version),
    }
}

pub fn check_for_update_from_url(api_url: &str, current_version: &str) -> Option<UpdateInfo> {
    let body = http_get_string(api_url, 512 * 1024).ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    if value.get("draft").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if value.get("prerelease").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let tag = value.get("tag_name")?.as_str()?;
    if !is_newer_version(tag, current_version) {
        return None;
    }
    let assets = value.get("assets")?.as_array()?;

    let manifest_url = assets
        .iter()
        .find(|asset| asset.get("name").and_then(Value::as_str) == Some("latest.json"))
        .and_then(|asset| asset.get("browser_download_url"))
        .and_then(Value::as_str);
    if let Some(manifest_url) = manifest_url
        && let Ok(manifest_body) = http_get_string(manifest_url, 128 * 1024)
        && let Some(info) = parse_manifest(&manifest_body)
        && is_newer_version(&info.version, current_version)
    {
        return Some(info);
    }

    // Fallback for releases without latest.json: tag + any .msi asset, no checksum.
    let msi = assets.iter().find(|asset| {
        asset
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".msi"))
    })?;
    let msi_url = msi.get("browser_download_url")?.as_str()?.to_string();
    let size = msi.get("size").and_then(Value::as_u64).unwrap_or(0);
    Some(UpdateInfo {
        version: normalize_version(tag),
        msi_url,
        sha256: String::new(),
        size,
    })
}

pub fn parse_manifest(json: &str) -> Option<UpdateInfo> {
    let value: Value = serde_json::from_str(json).ok()?;
    let version = normalize_version(value.get("version")?.as_str()?);
    let msi_url = value.get("msi_url")?.as_str()?.to_string();
    let sha256 = value
        .get("sha256")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let size = value.get("size").and_then(Value::as_u64).unwrap_or(0);
    if version.is_empty() || msi_url.is_empty() {
        return None;
    }
    Some(UpdateInfo {
        version,
        msi_url,
        sha256,
        size,
    })
}

pub fn normalize_version(text: &str) -> String {
    text.trim().trim_start_matches(['v', 'V']).to_string()
}

pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let normalized = normalize_version(text);
    let core = normalized.split(['-', '+']).next()?;
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let major = parts[0].parse().ok()?;
    let minor = parts[1].parse().ok()?;
    let patch = if parts.len() == 3 {
        parts[2].parse().ok()?
    } else {
        0
    };
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(latest), Some(current)) => latest > current,
        _ => false,
    }
}

/// The Store package update states, including unknown raw values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreUpdateState {
    Pending,
    Downloading,
    Deploying,
    Completed,
    Canceled,
    OtherError,
    LowBattery,
    WiFiRecommended,
    WiFiRequired,
    Unknown(i32),
}

impl StoreUpdateState {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::Pending,
            1 => Self::Downloading,
            2 => Self::Deploying,
            3 => Self::Completed,
            4 => Self::Canceled,
            5 => Self::OtherError,
            6 => Self::LowBattery,
            7 => Self::WiFiRecommended,
            8 => Self::WiFiRequired,
            other => Self::Unknown(other),
        }
    }

    /// Download/install progress for active states; terminal states report no progress.
    pub fn progress(self, progress: f64) -> Option<StoreUpdateProgress> {
        matches!(
            self,
            Self::Pending | Self::Downloading | Self::Deploying | Self::Completed
        )
        .then(|| StoreUpdateProgress {
            percent: store_update_percent(progress),
            installing: self == Self::Deploying || progress >= 0.8,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreUpdateProgress {
    pub percent: u32,
    pub installing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreUpdateFailure {
    LowBattery,
    WiFiRecommended,
    WiFiRequired,
    Other,
}

impl StoreUpdateFailure {
    pub fn message(self) -> &'static str {
        match self {
            Self::LowBattery => "Charge the battery and try again.",
            Self::WiFiRecommended => "Use Wi-Fi for this update.",
            Self::WiFiRequired => "Connect to Wi-Fi to install this update.",
            Self::Other => "Check your connection, or update from the Microsoft Store.",
        }
    }

    pub fn details(self) -> &'static str {
        match self {
            Self::LowBattery => "Battery level is too low.",
            Self::WiFiRecommended => "Wi-Fi is recommended for this update.",
            Self::WiFiRequired => "Wi-Fi is required to install this update.",
            Self::Other => "The Microsoft Store couldn't install the update.",
        }
    }

    /// State-specific `Details` text, with an HRESULT appended for generic Store failures.
    pub fn details_with_hresult(self, hresult: Option<i32>) -> String {
        match (self, hresult) {
            (Self::Other, Some(hresult)) => {
                format!("{} HRESULT 0x{:08X}.", self.details(), hresult as u32)
            }
            _ => self.details().to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreUpdateFinish {
    Installed,
    Canceled,
    Failed {
        failure: StoreUpdateFailure,
        hresult: Option<i32>,
    },
}

impl StoreUpdateFinish {
    pub const fn failed_other(hresult: Option<i32>) -> Self {
        Self::Failed {
            failure: StoreUpdateFailure::Other,
            hresult,
        }
    }

    pub fn failure_message(self) -> Option<&'static str> {
        match self {
            Self::Failed { failure, .. } => Some(failure.message()),
            _ => None,
        }
    }

    pub fn failure_details(self) -> Option<String> {
        match self {
            Self::Failed { failure, hresult } => Some(failure.details_with_hresult(hresult)),
            _ => None,
        }
    }
}

/// Maps the final `StorePackageUpdateState` of a request to the GUI outcome.
pub fn store_update_finish(raw_state: i32) -> StoreUpdateFinish {
    match StoreUpdateState::from_raw(raw_state) {
        StoreUpdateState::Completed => StoreUpdateFinish::Installed,
        StoreUpdateState::Canceled => StoreUpdateFinish::Canceled,
        StoreUpdateState::LowBattery => StoreUpdateFinish::Failed {
            failure: StoreUpdateFailure::LowBattery,
            hresult: None,
        },
        StoreUpdateState::WiFiRecommended => StoreUpdateFinish::Failed {
            failure: StoreUpdateFailure::WiFiRecommended,
            hresult: None,
        },
        StoreUpdateState::WiFiRequired => StoreUpdateFinish::Failed {
            failure: StoreUpdateFailure::WiFiRequired,
            hresult: None,
        },
        StoreUpdateState::OtherError
        | StoreUpdateState::Pending
        | StoreUpdateState::Downloading
        | StoreUpdateState::Deploying
        | StoreUpdateState::Unknown(_) => StoreUpdateFinish::failed_other(None),
    }
}

/// Converts a 0.0-1.0 Store progress value into a clamped whole percentage.
pub fn store_update_percent(progress: f64) -> u32 {
    if progress.is_nan() {
        return 0;
    }
    (progress.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// An update must not start while compression or trim export is running.
pub fn may_start_update(working: bool) -> bool {
    !working
}

/// A new compression must not start while an update is installing.
pub fn may_start_job(updating: bool) -> bool {
    !updating
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreFlowPhase {
    None,
    Available,
    Installing,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreFlowEvent {
    Found,
    InstallRequested,
    Progress,
    CancelRequested,
    Canceled,
    Installed,
    Failed,
    Dismissed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreFlowOutcome {
    pub phase: StoreFlowPhase,
    pub accepted: bool,
    pub close_window: bool,
}

/// Pure Store update UI state transition shared by the handlers and tests.
pub fn store_flow(phase: StoreFlowPhase, event: StoreFlowEvent, working: bool) -> StoreFlowOutcome {
    use StoreFlowEvent::{
        CancelRequested, Canceled, Dismissed, Failed, Found, InstallRequested, Installed, Progress,
    };
    use StoreFlowPhase::{Available, Failed as FailedPhase, Installing, None as NoUpdate};
    let unchanged = |accepted| StoreFlowOutcome {
        phase,
        accepted,
        close_window: false,
    };
    match (phase, event) {
        (NoUpdate, Found) => StoreFlowOutcome {
            phase: Available,
            accepted: true,
            close_window: false,
        },
        (Available, InstallRequested) if !working => StoreFlowOutcome {
            phase: Installing,
            accepted: true,
            close_window: false,
        },
        (Installing, Progress) | (Installing, CancelRequested) => StoreFlowOutcome {
            phase: Installing,
            accepted: true,
            close_window: false,
        },
        (Installing, Canceled) => StoreFlowOutcome {
            phase: Available,
            accepted: true,
            close_window: false,
        },
        (Installing, Installed) => StoreFlowOutcome {
            phase: NoUpdate,
            accepted: true,
            close_window: !working,
        },
        (Installing, Failed) => StoreFlowOutcome {
            phase: FailedPhase,
            accepted: true,
            close_window: false,
        },
        (Available | FailedPhase, Dismissed) => StoreFlowOutcome {
            phase: NoUpdate,
            accepted: true,
            close_window: false,
        },
        _ => unchanged(false),
    }
}

/// Downloads the MSI to `dest`, verifies SHA-256 when provided, and reports 0–100.
pub fn download_update(
    info: &UpdateInfo,
    dest: &Path,
    mut on_progress: impl FnMut(u32),
) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let file_name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "update.msi".to_string());
    let part = dest.with_file_name(format!("{file_name}.part"));
    let _ = fs::remove_file(&part);

    let result = download_to_file(info, &part, &mut on_progress);
    match result {
        Ok(()) => {
            if dest.exists() {
                let _ = fs::remove_file(dest);
            }
            fs::rename(&part, dest).map_err(|error| {
                let _ = fs::remove_file(&part);
                error.to_string()
            })
        }
        Err(error) => {
            let _ = fs::remove_file(&part);
            Err(error)
        }
    }
}

fn download_to_file(
    info: &UpdateInfo,
    part: &Path,
    on_progress: &mut impl FnMut(u32),
) -> Result<(), String> {
    let parsed = ParsedUrl::parse(&info.msi_url).ok_or("Invalid update URL")?;
    let handles = open_request(&parsed, "application/octet-stream")?;
    let response = Handles::new(handles);
    let file = File::create(part).map_err(|error| error.to_string())?;
    let mut writer = BufWriter::new(file);
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_percent = u32::MAX;
    let mut buffer = [0u8; 32 * 1024];
    loop {
        let read = read_chunk(response.request.0, &mut buffer)?;
        if read == 0 {
            break;
        }
        writer
            .write_all(&buffer[..read])
            .map_err(|error| error.to_string())?;
        hasher.update(&buffer[..read]);
        downloaded += read as u64;
        if let Some(percent) = downloaded.saturating_mul(100).checked_div(info.size) {
            let percent = percent.min(100) as u32;
            if percent != last_percent {
                last_percent = percent;
                on_progress(percent);
            }
        }
    }
    writer.flush().map_err(|error| error.to_string())?;
    if info.size > 0 && downloaded != info.size {
        return Err(format!(
            "Download incomplete ({downloaded} of {} bytes)",
            info.size
        ));
    }
    let digest = format!("{:x}", hasher.finalize());
    if !info.sha256.is_empty() && !digest.eq_ignore_ascii_case(&info.sha256) {
        return Err("Checksum mismatch".to_string());
    }
    Ok(())
}

fn msiexec(msi_path: &Path) -> Command {
    let mut command = Command::new("msiexec.exe");
    command
        .arg("/i")
        .arg(msi_path)
        .args(["/passive", "/norestart"])
        .creation_flags(CREATE_NO_WINDOW);
    command
}

/// Launches the downloaded MSI (per-machine install; Windows shows the elevation prompt).
///
/// The MSI reopens the app after a successful update. A copy of the CLI outside the install
/// folder waits for the result and reopens `app` after a failed one.
pub fn install_update(msi_path: &Path, app: &Path) -> Result<(), String> {
    let helper = msi_path.with_file_name(UPDATE_HELPER);
    let started = fs::copy(app.with_file_name("BornCompress-cli.exe"), &helper).and_then(|_| {
        let mut command = Command::new(&helper);
        if let Some(dir) = msi_path.parent() {
            command.current_dir(dir);
        }
        command
            .arg(INSTALL_UPDATE_ARG)
            .arg(msi_path)
            .arg(app)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    });
    // Without the helper the update still installs; only the failure message is lost.
    started
        .or_else(|_| msiexec(msi_path).spawn())
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Runs the MSI to the end and reopens `app` if it failed. Returns the msiexec exit code.
pub fn install_and_report(msi_path: &Path, app: &Path) -> i32 {
    let code = msiexec(msi_path)
        .status()
        .ok()
        .and_then(|status| status.code())
        .unwrap_or(-1);
    if !install_succeeded(code) {
        let mut command = Command::new(app);
        if let Some(dir) = app.parent() {
            command.current_dir(dir);
        }
        let _ = command.arg(format!("{UPDATE_FAILED_ARG}{code}")).spawn();
    }
    code
}

/// 1641 and 3010 mean installed, with a restart started or needed.
fn install_succeeded(code: i32) -> bool {
    matches!(code, 0 | 1641 | 3010)
}

// ---------------------------------------------------------------------------
// WinHTTP helpers
// ---------------------------------------------------------------------------

struct ParsedUrl {
    secure: bool,
    host: String,
    port: u16,
    path: String,
}

impl ParsedUrl {
    fn parse(url: &str) -> Option<Self> {
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else {
            let rest = url.strip_prefix("http://")?;
            (false, rest)
        };
        let (host_port, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let (host, port) = match host_port.rsplit_once(':') {
            Some((host, port)) if port.chars().all(|c| c.is_ascii_digit()) => {
                (host, port.parse::<u16>().ok()?)
            }
            _ => (host_port, if secure { 443 } else { 80 }),
        };
        if host.is_empty() {
            return None;
        }
        Some(Self {
            secure,
            host: host.to_string(),
            port,
            path: path.to_string(),
        })
    }

    fn is_local(&self) -> bool {
        self.host.eq_ignore_ascii_case("localhost") || self.host == "127.0.0.1"
    }
}

struct InternetHandle(*mut c_void);

impl Drop for InternetHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

struct Handles {
    // Fields drop in declaration order: request before connect before session.
    request: InternetHandle,
    _connect: InternetHandle,
    _session: InternetHandle,
}

impl Handles {
    fn new((session, connect, request): (InternetHandle, InternetHandle, InternetHandle)) -> Self {
        Self {
            request,
            _connect: connect,
            _session: session,
        }
    }
}

fn open_request(
    parsed: &ParsedUrl,
    accept: &str,
) -> Result<(InternetHandle, InternetHandle, InternetHandle), String> {
    let agent = wide(&format!("BornCompress/{}", env!("CARGO_PKG_VERSION")));
    let access_type = if parsed.is_local() {
        WINHTTP_ACCESS_TYPE_NO_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    };
    let session = InternetHandle(unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            access_type,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err("WinHttpOpen failed".to_string());
    }
    unsafe {
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 10_000);
    }
    let host = wide(&parsed.host);
    let connect =
        InternetHandle(unsafe { WinHttpConnect(session.0, host.as_ptr(), parsed.port, 0) });
    if connect.0.is_null() {
        return Err("WinHttpConnect failed".to_string());
    }
    let verb = wide("GET");
    let path = wide(&parsed.path);
    let flags = if parsed.secure {
        WINHTTP_FLAG_SECURE
    } else {
        0
    };
    let request = InternetHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            flags,
        )
    });
    if request.0.is_null() {
        return Err("WinHttpOpenRequest failed".to_string());
    }
    let headers = wide(&format!(
        "Accept: {accept}\r\nUser-Agent: BornCompress/{}\r\n",
        env!("CARGO_PKG_VERSION")
    ));
    let sent = unsafe {
        WinHttpSendRequest(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            std::ptr::null(),
            0,
            0,
            0,
        )
    };
    if sent == 0 {
        return Err("WinHttpSendRequest failed".to_string());
    }
    let received = unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) };
    if received == 0 {
        return Err("WinHttpReceiveResponse failed".to_string());
    }
    let mut status: u32 = 0;
    let mut length = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut length,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err("WinHttpQueryHeaders failed".to_string());
    }
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    Ok((session, connect, request))
}

fn read_chunk(request: *mut c_void, buffer: &mut [u8]) -> Result<usize, String> {
    let mut read: u32 = 0;
    let ok = unsafe {
        WinHttpReadData(
            request,
            buffer.as_mut_ptr().cast(),
            buffer.len() as u32,
            &mut read,
        )
    };
    if ok == 0 {
        return Err("WinHttpReadData failed".to_string());
    }
    Ok(read as usize)
}

fn http_get_string(url: &str, max_bytes: usize) -> Result<String, String> {
    let parsed = ParsedUrl::parse(url).ok_or("Invalid URL")?;
    let handles = open_request(&parsed, "application/vnd.github+json")?;
    let response = Handles::new(handles);
    let mut body = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let read = read_chunk(response.request.0, &mut buffer)?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read]);
        if body.len() > max_bytes {
            return Err("Response too large".to_string());
        }
    }
    String::from_utf8(body).map_err(|error| error.to_string())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    #[test]
    fn parses_and_compares_versions() {
        assert_eq!(parse_version("v1.4.0"), Some((1, 4, 0)));
        assert_eq!(parse_version("1.5"), Some((1, 5, 0)));
        assert_eq!(parse_version("v2.0.1-beta"), Some((2, 0, 1)));
        assert_eq!(parse_version("invalid"), None);
        assert!(is_newer_version("v1.5.0", "1.4.0"));
        assert!(!is_newer_version("v1.4.0", "1.4.0"));
        assert!(!is_newer_version("v1.3.9", "1.4.0"));
        assert!(!is_newer_version("garbage", "1.4.0"));
    }

    #[test]
    fn parses_manifest_and_rejects_incomplete() {
        let info = parse_manifest(
            r#"{"version":"v1.5.0","msi_url":"https://example.test/BornCompress-Setup.msi","sha256":"ABCD","size":42}"#,
        )
        .unwrap();
        assert_eq!(info.version, "1.5.0");
        assert_eq!(info.sha256, "abcd");
        assert_eq!(info.size, 42);
        assert!(parse_manifest(r#"{"version":"1.5.0"}"#).is_none());
        assert!(parse_manifest("not json").is_none());
    }

    #[test]
    fn store_update_maps_every_state_progress_and_failure() {
        let states = [
            (0, StoreUpdateState::Pending),
            (1, StoreUpdateState::Downloading),
            (2, StoreUpdateState::Deploying),
            (3, StoreUpdateState::Completed),
            (4, StoreUpdateState::Canceled),
            (5, StoreUpdateState::OtherError),
            (6, StoreUpdateState::LowBattery),
            (7, StoreUpdateState::WiFiRecommended),
            (8, StoreUpdateState::WiFiRequired),
            (9, StoreUpdateState::Unknown(9)),
            (-1, StoreUpdateState::Unknown(-1)),
        ];
        for (raw, expected) in states {
            assert_eq!(StoreUpdateState::from_raw(raw), expected);
            assert_eq!(
                expected.progress(0.5),
                matches!(
                    expected,
                    StoreUpdateState::Pending
                        | StoreUpdateState::Downloading
                        | StoreUpdateState::Deploying
                        | StoreUpdateState::Completed
                )
                .then_some(StoreUpdateProgress {
                    percent: 50,
                    installing: expected == StoreUpdateState::Deploying,
                })
            );
        }
        assert_eq!(store_update_finish(3), StoreUpdateFinish::Installed);
        assert_eq!(store_update_finish(4), StoreUpdateFinish::Canceled);
        assert_eq!(
            store_update_finish(6),
            StoreUpdateFinish::Failed {
                failure: StoreUpdateFailure::LowBattery,
                hresult: None,
            }
        );
        assert_eq!(
            store_update_finish(7),
            StoreUpdateFinish::Failed {
                failure: StoreUpdateFailure::WiFiRecommended,
                hresult: None,
            }
        );
        assert_eq!(
            store_update_finish(8),
            StoreUpdateFinish::Failed {
                failure: StoreUpdateFailure::WiFiRequired,
                hresult: None,
            }
        );
        for raw in [0, 1, 2, 5, 9, -1] {
            let finish = store_update_finish(raw);
            assert_eq!(finish, StoreUpdateFinish::failed_other(None));
            assert_eq!(
                finish.failure_message(),
                Some(StoreUpdateFailure::Other.message())
            );
            assert_eq!(
                finish.failure_details().as_deref(),
                Some("The Microsoft Store couldn't install the update.")
            );
        }
        assert_eq!(store_update_finish(3).failure_message(), None);
        assert_eq!(store_update_finish(4).failure_details(), None);
    }

    #[test]
    fn store_update_failure_copy_matches_each_cause() {
        assert_eq!(
            StoreUpdateFailure::LowBattery.message(),
            "Charge the battery and try again."
        );
        assert_eq!(
            StoreUpdateFailure::WiFiRecommended.message(),
            "Use Wi-Fi for this update."
        );
        assert_eq!(
            StoreUpdateFailure::WiFiRequired.message(),
            "Connect to Wi-Fi to install this update."
        );
        assert_eq!(
            StoreUpdateFailure::Other.message(),
            "Check your connection, or update from the Microsoft Store."
        );
        assert_eq!(
            StoreUpdateFailure::LowBattery.details(),
            "Battery level is too low."
        );
        assert_eq!(
            StoreUpdateFailure::WiFiRecommended.details(),
            "Wi-Fi is recommended for this update."
        );
        assert_eq!(
            StoreUpdateFailure::WiFiRequired.details(),
            "Wi-Fi is required to install this update."
        );
        assert_eq!(
            StoreUpdateFailure::Other.details(),
            "The Microsoft Store couldn't install the update."
        );
        let failed = StoreUpdateFinish::failed_other(Some(0x8007_0005_u32 as i32));
        assert_eq!(
            failed.failure_message(),
            Some("Check your connection, or update from the Microsoft Store.")
        );
        assert_eq!(
            failed.failure_details().as_deref(),
            Some("The Microsoft Store couldn't install the update. HRESULT 0x80070005.")
        );
        // State-specific failures keep their own details even when an HRESULT is present.
        let battery = StoreUpdateFinish::Failed {
            failure: StoreUpdateFailure::LowBattery,
            hresult: Some(0x8007_0005_u32 as i32),
        };
        assert_eq!(
            battery.failure_details().as_deref(),
            Some("Battery level is too low.")
        );
        assert_eq!(
            StoreUpdateFinish::failed_other(None)
                .failure_details()
                .as_deref(),
            Some("The Microsoft Store couldn't install the update.")
        );
    }

    #[test]
    fn store_update_progress_switches_to_installing_at_deploying_or_eighty_percent() {
        assert_eq!(store_update_percent(f64::NAN), 0);
        assert_eq!(store_update_percent(-1.0), 0);
        assert_eq!(store_update_percent(0.0), 0);
        assert_eq!(store_update_percent(0.425), 43);
        assert_eq!(store_update_percent(0.8), 80);
        assert_eq!(store_update_percent(1.0), 100);
        assert_eq!(store_update_percent(1.5), 100);
        assert_eq!(store_update_percent(f64::INFINITY), 100);
        assert_eq!(store_update_percent(f64::NEG_INFINITY), 0);
        let downloading = StoreUpdateState::Downloading.progress(0.79).unwrap();
        assert_eq!(
            downloading,
            StoreUpdateProgress {
                percent: 79,
                installing: false
            }
        );
        let installing = StoreUpdateState::Downloading.progress(0.8).unwrap();
        assert!(installing.installing);
        assert_eq!(installing.percent, 80);
        let deploying = StoreUpdateState::Deploying.progress(0.2).unwrap();
        assert!(deploying.installing);
        assert!(
            !StoreUpdateState::Completed
                .progress(0.7)
                .unwrap()
                .installing
        );
        assert!(StoreUpdateState::Canceled.progress(0.9).is_none());
    }

    #[test]
    fn store_update_flow_covers_compress_cancel_retry_late_progress_and_working_completion() {
        use StoreFlowEvent::{
            CancelRequested, Canceled, Dismissed, Failed, Found, InstallRequested, Installed,
            Progress,
        };
        use StoreFlowPhase::{Available, Failed as FailedPhase, Installing, None as NoUpdate};

        // An update cannot start while a job is working, and a job cannot start while installing.
        let found = store_flow(NoUpdate, Found, false);
        assert_eq!(found.phase, Available);
        assert!(found.accepted);
        let blocked = store_flow(Available, InstallRequested, true);
        assert!(!blocked.accepted);
        assert_eq!(blocked.phase, Available);
        assert!(may_start_update(false));
        assert!(!may_start_update(true));
        assert!(!may_start_job(true));
        assert!(may_start_job(false));
        for event in [Progress, Canceled, CancelRequested, Installed, Failed] {
            let outcome = store_flow(NoUpdate, event, false);
            assert!(!outcome.accepted);
            assert_eq!(outcome.phase, NoUpdate);
        }

        // Cancel request keeps installing until the operation reports Canceled, then retry works.
        let started = store_flow(Available, InstallRequested, false);
        assert!(started.accepted);
        assert_eq!(started.phase, Installing);
        let cancel_requested = store_flow(Installing, CancelRequested, false);
        assert!(cancel_requested.accepted);
        assert_eq!(cancel_requested.phase, Installing);
        let canceled = store_flow(Installing, Canceled, false);
        assert!(canceled.accepted);
        assert!(!canceled.close_window);
        assert_eq!(canceled.phase, Available);
        let retried = store_flow(canceled.phase, InstallRequested, false);
        assert!(retried.accepted);
        assert_eq!(retried.phase, Installing);

        // Late progress after completion is ignored.
        let done = store_flow(Installing, Installed, false);
        assert!(done.accepted);
        assert!(done.close_window);
        assert_eq!(done.phase, NoUpdate);
        let late = store_flow(done.phase, Progress, false);
        assert!(!late.accepted);
        assert_eq!(late.phase, NoUpdate);

        // Completed while working updates the phase but never closes the window.
        let completed_working = store_flow(Installing, Installed, true);
        assert!(completed_working.accepted);
        assert!(!completed_working.close_window);
        assert_eq!(completed_working.phase, NoUpdate);

        // Failure clears installing, cannot be dismissed while installing, and can be dismissed after.
        let failed = store_flow(Installing, Failed, false);
        assert!(failed.accepted);
        assert!(!failed.close_window);
        assert_eq!(failed.phase, FailedPhase);
        let ignore_dismiss = store_flow(Installing, Dismissed, false);
        assert!(!ignore_dismiss.accepted);
        assert_eq!(ignore_dismiss.phase, Installing);
        let dismissed = store_flow(FailedPhase, Dismissed, false);
        assert!(dismissed.accepted);
        assert_eq!(dismissed.phase, NoUpdate);
    }

    #[test]
    fn restart_codes_count_as_installed() {
        for code in [0, 1641, 3010] {
            assert!(install_succeeded(code));
        }
        // Cancelled, fatal error, another install running, msiexec not started.
        for code in [1602, 1603, 1618, -1] {
            assert!(!install_succeeded(code));
        }
    }

    fn spawn_server(
        listener: TcpListener,
        responses: Vec<(&'static str, Vec<u8>)>,
    ) -> (Arc<AtomicBool>, thread::JoinHandle<()>) {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                let mut request = [0u8; 2048];
                let _ = stream.read(&mut request);
                let request_text = String::from_utf8_lossy(&request);
                let path = request_text
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (status, body) = responses
                    .iter()
                    .find(|(route, _)| *route == path)
                    .map(|(_, body)| ("200 OK", body.clone()))
                    .unwrap_or(("404 Not Found", b"not found".to_vec()));
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        (stop, handle)
    }

    #[test]
    fn reads_and_formats_repo_stars() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let (stop, _handle) = spawn_server(
            listener,
            vec![
                ("/site", br#"{"total":196,"stars":34}"#.to_vec()),
                ("/old-site", br#"{"total":196}"#.to_vec()),
                ("/repo", br#"{"stargazers_count":33}"#.to_vec()),
            ],
        );
        let stars = |site: &str, github: &str| {
            fetch_repo_stars_from(&format!("{base}{site}"), &format!("{base}{github}"))
        };
        assert_eq!(stars("/site", "/missing"), Some(34));
        assert_eq!(stars("/old-site", "/repo"), Some(33));
        assert_eq!(stars("/missing", "/repo"), Some(33));
        assert_eq!(stars("/missing", "/missing"), None);
        stop.store(true, Ordering::SeqCst);

        for (count, text) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1k"),
            (1_250, "1.2k"),
            (15_300, "15k"),
        ] {
            assert_eq!(format_count(count), text);
        }
    }

    #[test]
    fn update_check_reads_release_and_manifest() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let manifest = format!(
            r#"{{"version":"1.5.0","msi_url":"{base}/BornCompress-Setup.msi","sha256":"","size":0}}"#
        );
        let release = format!(
            r#"{{"tag_name":"v1.5.0","draft":false,"prerelease":false,"assets":[{{"name":"latest.json","browser_download_url":"{base}/latest.json"}},{{"name":"BornCompress-Setup.msi","browser_download_url":"{base}/BornCompress-Setup.msi","size":1234}}]}}"#
        );
        let (stop, _handle) = spawn_server(
            listener,
            vec![
                ("/release.json", release.into_bytes()),
                ("/latest.json", manifest.into_bytes()),
            ],
        );
        let info = check_for_update_from_url(&format!("{base}/release.json"), "1.4.0").unwrap();
        assert_eq!(info.version, "1.5.0");
        assert_eq!(info.sha256, "");
        assert!(info.msi_url.ends_with("/BornCompress-Setup.msi"));
        assert!(check_for_update_from_url(&format!("{base}/release.json"), "1.5.0").is_none());
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn update_check_prefers_manifest_and_falls_back_to_api() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let manifest = format!(
            r#"{{"version":"1.5.0","msi_url":"{base}/manifest.msi","sha256":"ab","size":1}}"#
        );
        let release = format!(
            r#"{{"tag_name":"v1.6.0","assets":[{{"name":"api.msi","browser_download_url":"{base}/api.msi","size":1}}]}}"#
        );
        let (stop, _handle) = spawn_server(
            listener,
            vec![
                ("/latest.json", manifest.into_bytes()),
                ("/broken.json", b"<html>".to_vec()),
                ("/release.json", release.into_bytes()),
            ],
        );
        let api = format!("{base}/release.json");
        let check = |manifest: &str, api: Option<&str>, current: &str| {
            check_for_update_from(&format!("{base}/{manifest}"), api, current)
                .map(|info| info.version)
        };
        assert_eq!(
            check("latest.json", Some(&api), "1.4.0").as_deref(),
            Some("1.5.0")
        );
        // A readable manifest settles it, without asking the API.
        assert_eq!(check("latest.json", Some(&api), "1.5.0"), None);
        for unreadable in ["missing.json", "broken.json"] {
            assert_eq!(
                check(unreadable, Some(&api), "1.5.0").as_deref(),
                Some("1.6.0")
            );
            assert_eq!(check(unreadable, None, "1.5.0"), None);
        }
        stop.store(true, Ordering::SeqCst);
    }

    #[test]
    fn download_verifies_checksum_and_reports_progress() {
        let payload = vec![7u8; 64 * 1024];
        let sha = {
            let mut hasher = Sha256::new();
            hasher.update(&payload);
            format!("{:x}", hasher.finalize())
        };
        let (base, stop, _handle) = {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
            let (stop, handle) =
                spawn_server(listener, vec![("/BornCompress-Setup.msi", payload.clone())]);
            (base, stop, handle)
        };
        let info = UpdateInfo {
            version: "1.5.0".to_string(),
            msi_url: format!("{base}/BornCompress-Setup.msi"),
            sha256: sha.clone(),
            size: payload.len() as u64,
        };
        let dir = std::env::temp_dir().join(format!(
            "borncompress-update-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dest = dir.join("update.msi");
        let mut last = 0;
        download_update(&info, &dest, |percent| last = percent).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), payload);
        assert_eq!(last, 100);

        let mut bad = info.clone();
        bad.sha256 = "00".repeat(32);
        let bad_dest = dir.join("bad.msi");
        assert!(download_update(&bad, &bad_dest, |_| {}).is_err());
        assert!(!bad_dest.exists());
        let part = dir.join("bad.msi.part");
        assert!(!part.exists());
        let _ = fs::remove_dir_all(&dir);
        stop.store(true, Ordering::SeqCst);
    }
}
