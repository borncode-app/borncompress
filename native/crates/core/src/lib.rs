//! BornCompress — shared compression logic (no UI dependencies).

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub mod update;

pub use update::{
    INSTALL_UPDATE_ARG, StoreFlowEvent, StoreFlowOutcome, StoreFlowPhase, StoreUpdateFailure,
    StoreUpdateFinish, StoreUpdateProgress, StoreUpdateState, UPDATE_FAILED_ARG, UPDATE_REPO,
    UPDATED_ARG, UpdateInfo, check_for_update, download_update, fetch_repo_stars, format_count,
    install_and_report, install_update, may_start_job, may_start_update, store_flow,
    store_update_finish, store_update_percent,
};

/// Hard output limit: 19 MB, under Discord's 20 MB free upload limit.
pub const MAX_OUTPUT_BYTES: u64 = 19_000_000;
/// Bitrate target; the gap to `MAX_OUTPUT_BYTES` absorbs normal encoder overshoot.
pub const TARGET_FILESIZE_MB: f64 = 17.5;
pub const AUDIO_BITRATE_KBPS: u32 = 128;
pub const MIN_VIDEO_BITRATE_KBPS: f64 = 64.0;
pub const MAX_WARN_DURATION_SECONDS: f64 = 300.0;
/// Inputs at or below the output limit are copied/remuxed instead of re-encoded.
pub const COPY_MAX_BYTES: u64 = MAX_OUTPUT_BYTES;
/// x264 encodes larger than 2560x1440 (4K and cropped/portrait 4K) cap decoder/encoder threads
/// and lookahead to bound frame memory; 1440p and smaller keep the 1.6.0 command.
const LARGE_FRAME_PIXELS: u64 = 2560 * 1440;
const LARGE_X264_DECODER_THREADS: &str = "8";
const LARGE_X264_ENCODER_THREADS: &str = "12";
const LARGE_X264_LOOKAHEAD: &str = "15";
/// FFmpeg's automatic decoder thread cap (`MAX_AUTO_THREADS`).
const FFMPEG_MAX_AUTO_THREADS: usize = 16;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_DETAILS_BYTES: usize = 8 * 1024;
const MAX_ENCODE_ATTEMPTS: u32 = 4;
const RETRY_MARGIN: f64 = 0.95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoder {
    Nvenc,
    X264,
}

impl Encoder {
    pub fn label(self) -> &'static str {
        match self {
            Self::Nvenc => "NVENC",
            Self::X264 => "x264",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CoreError {
    TooLong,
    InputMissing(PathBuf),
    SameFile(PathBuf),
    ProbeFailed(String),
    FfmpegFailed { code: Option<i32>, details: String },
    Io(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => {
                write!(
                    f,
                    "Video is too long for the current file size / audio budget"
                )
            }
            Self::InputMissing(path) => write!(f, "Input file not found: {}", path.display()),
            Self::SameFile(path) => write!(
                f,
                "Output must be a different file from the source: {}",
                path.display()
            ),
            Self::ProbeFailed(details) => write!(f, "Could not read video duration: {details}"),
            Self::FfmpegFailed { code, details } => match code {
                Some(code) => write!(f, "FFmpeg exited with code {code}: {details}"),
                None => write!(f, "FFmpeg failed: {details}"),
            },
            Self::Io(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrimRange {
    pub start: f64,
    pub end: f64,
}

impl TrimRange {
    pub fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

#[derive(Clone, Debug)]
pub struct EncodeOptions {
    pub target_mb: f64,
    pub audio_kbps: u32,
    pub encoder: Encoder,
    /// Input/output pixel dimensions when known from the ffmpeg probe.
    pub resolution: Option<(u32, u32)>,
    /// Logical CPUs available to this process when known; `None` omits auto-thread caps.
    pub cpus: Option<usize>,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            target_mb: TARGET_FILESIZE_MB,
            audio_kbps: AUDIO_BITRATE_KBPS,
            encoder: Encoder::X264,
            resolution: None,
            cpus: None,
        }
    }
}

/// Logical CPUs available to this process (follows affinity), or `None` when unknown.
pub fn available_cpus() -> Option<usize> {
    thread::available_parallelism().ok().map(|cpus| cpus.get())
}

fn is_large_x264(options: &EncodeOptions) -> bool {
    options.encoder == Encoder::X264
        && options.resolution.is_some_and(|(width, height)| {
            u64::from(width) * u64::from(height) > LARGE_FRAME_PIXELS
        })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LargeX264Caps {
    decoder_threads: Option<&'static str>,
    encoder_threads: Option<&'static str>,
}

/// Caps that only lower FFmpeg's and x264's automatic thread counts.
///
/// FFmpeg 9.1 frame decoding uses `min(cpus + 1, 16)` threads and slice decoding uses
/// `min(min(cpus, ceil(height / 16)) + 1, 16)`; x264 uses
/// `min(cpus * 3 / 2, max(1, floor(height / 16) / 2))` (frame threads, not sliced).
/// Passing a cap larger than the automatic value would raise memory use on small CPUs,
/// so each `-threads` option is emitted only when its automatic count is above it.
fn large_x264_caps(cpus: Option<usize>, height: u32) -> LargeX264Caps {
    let Some(cpus) = cpus.filter(|&cpus| cpus > 1) else {
        return LargeX264Caps::default();
    };
    let height = u64::from(height);
    let frame_decoder = (cpus + 1).min(FFMPEG_MAX_AUTO_THREADS);
    let slice_cpus = cpus.min(usize::try_from(height.div_ceil(16)).unwrap_or(usize::MAX));
    let slice_decoder = if slice_cpus > 1 {
        (slice_cpus + 1).min(FFMPEG_MAX_AUTO_THREADS)
    } else {
        1
    };
    let decoder_auto = frame_decoder.min(slice_decoder);
    let x264_height_cap = usize::try_from((height.div_ceil(16) / 2).max(1)).unwrap_or(usize::MAX);
    let encoder_auto = cpus.saturating_mul(3) / 2;
    let encoder_auto = encoder_auto.min(x264_height_cap);
    LargeX264Caps {
        decoder_threads: (decoder_auto > 8).then_some(LARGE_X264_DECODER_THREADS),
        encoder_threads: (encoder_auto > 12).then_some(LARGE_X264_ENCODER_THREADS),
    }
}

#[derive(Clone, Debug)]
pub struct CommandPlan {
    pub command: Vec<OsString>,
    pub video_kbps: f64,
}

impl CommandPlan {
    pub fn output(&self) -> Option<&OsStr> {
        self.command.last().map(OsString::as_os_str)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CancelFlag(Arc<AtomicBool>);

impl CancelFlag {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
pub enum RunOutcome {
    Done { size_mb: f64 },
    Cancelled,
    Failed { code: Option<i32>, details: String },
}

pub fn calculate_video_bitrate(duration: f64, target_mb: f64, audio_kbps: u32) -> f64 {
    if duration <= 0.0 {
        return 0.0;
    }
    let target_total_kbps = (target_mb * 8.0 * 1024.0) / duration;
    target_total_kbps - audio_kbps as f64
}

pub fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).trunc() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours} h {minutes} min")
    } else if minutes > 0 {
        format!("{minutes} min {secs} sec")
    } else {
        format!("{secs} sec")
    }
}

/// Turns an FFmpeg progress line (`time=HH:MM:SS.ms`) into seconds.
pub fn parse_ffmpeg_time(line: &str) -> Option<f64> {
    let bytes = line.as_bytes();
    let mut search_from = 0;
    while let Some(relative) = find_subslice(&bytes[search_from..], b"time=") {
        let start = search_from + relative + 5;
        let mut end = start;
        while end < bytes.len() && is_time_char(bytes[end]) {
            end += 1;
        }
        if end > start {
            return match line.get(start..end) {
                Some(captured) => parse_captured_time(captured),
                None => None,
            };
        }
        search_from += relative + 1;
    }
    None
}

fn parse_captured_time(captured: &str) -> Option<f64> {
    let parts: Vec<&str> = captured.split(':').collect();
    match parts.as_slice() {
        [h, m, s] => Some(
            h.parse::<f64>().ok()? * 3600.0
                + m.parse::<f64>().ok()? * 60.0
                + s.parse::<f64>().ok()?,
        ),
        [m, s] => Some(m.parse::<f64>().ok()? * 60.0 + s.parse::<f64>().ok()?),
        [s] => s.parse::<f64>().ok(),
        _ => None,
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn is_time_char(byte: u8) -> bool {
    byte.is_ascii_digit() || byte == b':' || byte == b'.'
}

pub fn should_copy_source(input: &Path) -> bool {
    fs::metadata(input)
        .map(|meta| meta.len() <= COPY_MAX_BYTES)
        .unwrap_or(false)
}

/// Default MP4 output: `{stem}_compressed_19mb.mp4` in `output_dir` when that folder exists,
/// otherwise next to the source. The GUI passes its remembered Save-to folder; the CLI passes `None`.
pub fn default_output_path(input: &Path, output_dir: Option<&Path>) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".to_string());
    let file_name = format!("{stem}_compressed_19mb.mp4");
    if let Some(dir) = output_dir.filter(|dir| dir.is_dir()) {
        return dir.join(file_name);
    }
    match input.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(file_name),
        _ => PathBuf::from(file_name),
    }
}

/// `path` when no file has that name yet, otherwise the first free `{stem}_2`, `{stem}_3`, ...
pub fn free_output_path(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    (2u32..)
        .map(|number| path.with_file_name(format!("{stem}_{number}.{extension}")))
        .find(|candidate| !candidate.exists())
        .unwrap_or_else(|| path.to_path_buf())
}

/// Per-user GUI data folder (`%APPDATA%\BornCompress`).
fn settings_dir() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    if appdata.is_empty() {
        return None;
    }
    Some(PathBuf::from(appdata).join("BornCompress"))
}

/// Per-user GUI settings file (`%APPDATA%\BornCompress\settings.json`).
fn settings_file() -> Option<PathBuf> {
    settings_dir().map(|dir| dir.join("settings.json"))
}

fn activity_lock_file() -> Option<PathBuf> {
    settings_dir().map(|dir| dir.join("activity.lock"))
}

/// Why an activity lock could not be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityLockError {
    /// Another window holds a conflicting lock.
    Busy,
    /// The lock file or its folder could not be opened.
    Unavailable,
}

/// Cross-instance activity lock for the Store build.
///
/// Encoders take a shared lock (several windows can compress together); a Store update install
/// takes an exclusive lock. Closing the file handle releases the lock, including after a crash.
pub struct ActivityLock {
    _file: fs::File,
}

impl ActivityLock {
    pub fn try_shared() -> Result<Self, ActivityLockError> {
        let path = activity_lock_file().ok_or(ActivityLockError::Unavailable)?;
        Self::try_shared_at(&path)
    }

    pub fn try_exclusive() -> Result<Self, ActivityLockError> {
        let path = activity_lock_file().ok_or(ActivityLockError::Unavailable)?;
        Self::try_exclusive_at(&path)
    }

    pub fn try_shared_at(path: &Path) -> Result<Self, ActivityLockError> {
        Self::try_lock_at(path, true)
    }

    pub fn try_exclusive_at(path: &Path) -> Result<Self, ActivityLockError> {
        Self::try_lock_at(path, false)
    }

    fn try_lock_at(path: &Path, shared: bool) -> Result<Self, ActivityLockError> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|_| ActivityLockError::Unavailable)?;
        }
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .map_err(|_| ActivityLockError::Unavailable)?;
        let result = if shared {
            file.try_lock_shared()
        } else {
            file.try_lock()
        };
        match result {
            Ok(()) => Ok(Self { _file: file }),
            Err(fs::TryLockError::WouldBlock) => Err(ActivityLockError::Busy),
            Err(fs::TryLockError::Error(_)) => Err(ActivityLockError::Unavailable),
        }
    }
}

type Settings = serde_json::Map<String, serde_json::Value>;

/// Serializes settings reads and writes across windows. Best effort when the lock file cannot be opened.
fn settings_lock(settings: &Path, shared: bool) -> Option<fs::File> {
    if let Some(parent) = settings
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        let _ = fs::create_dir_all(parent);
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(settings.with_extension("lock"))
        .ok()?;
    let result = if shared {
        file.lock_shared()
    } else {
        file.lock()
    };
    result.ok()?;
    Some(file)
}

fn read_settings_unlocked(settings: &Path) -> Settings {
    fs::read_to_string(settings)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Missing or damaged settings read as empty.
fn read_settings(settings: &Path) -> Settings {
    let _lock = settings_lock(settings, true);
    read_settings_unlocked(settings)
}

/// Changes some settings and keeps the others.
fn update_settings(settings: &Path, edit: impl FnOnce(&mut Settings)) -> Result<(), CoreError> {
    modify_settings(settings, edit).map(|_| ())
}

fn modify_settings<T>(
    settings: &Path,
    edit: impl FnOnce(&mut Settings) -> T,
) -> Result<T, CoreError> {
    if let Some(parent) = settings
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)?;
    }
    let _lock = settings_lock(settings, false);
    let mut values = read_settings_unlocked(settings);
    let result = edit(&mut values);
    fs::write(settings, serde_json::Value::Object(values).to_string())?;
    Ok(result)
}

fn read_default_output_dir(settings: &Path) -> Option<PathBuf> {
    let values = read_settings(settings);
    let dir = PathBuf::from(values.get("default_output_dir")?.as_str()?);
    dir.is_dir().then_some(dir)
}

fn write_default_output_dir(settings: &Path, dir: &Path) -> Result<(), CoreError> {
    update_settings(settings, |values| {
        values.insert(
            "default_output_dir".to_string(),
            dir.to_string_lossy().into(),
        );
    })
}

fn read_save_beside_video(settings: &Path) -> bool {
    read_settings(settings)
        .get("save_beside_video")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn write_save_beside_video(settings: &Path, enabled: bool) -> Result<(), CoreError> {
    update_settings(settings, |values| {
        values.insert("save_beside_video".to_string(), enabled.into());
    })
}

/// Whether outputs go next to their source instead of the remembered Save-to folder.
pub fn load_save_beside_video() -> bool {
    settings_file().is_some_and(|path| read_save_beside_video(&path))
}

/// Remembers that choice for later GUI runs (best effort). The remembered folder is kept.
pub fn remember_save_beside_video(enabled: bool) -> Result<(), CoreError> {
    settings_file().map_or(Ok(()), |path| write_save_beside_video(&path, enabled))
}

/// Playback volume of the Trim preview. It never changes the compressed file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrimVolume {
    /// 0 to 100.
    pub percent: u8,
    pub muted: bool,
}

impl Default for TrimVolume {
    fn default() -> Self {
        Self {
            percent: 100,
            muted: false,
        }
    }
}

impl TrimVolume {
    pub fn is_silent(self) -> bool {
        self.muted || self.percent == 0
    }

    /// Picking a level also unmutes.
    pub fn with_level(self, percent: f64) -> Self {
        Self {
            percent: percent.round().clamp(0.0, 100.0) as u8,
            muted: false,
        }
    }

    /// Unmuting at level 0 goes to half volume so that sound comes back.
    pub fn toggled(self) -> Self {
        if !self.is_silent() {
            return Self {
                muted: true,
                ..self
            };
        }
        Self {
            percent: if self.percent == 0 { 50 } else { self.percent },
            muted: false,
        }
    }
}

fn read_trim_volume(settings: &Path) -> TrimVolume {
    let values = read_settings(settings);
    let default = TrimVolume::default();
    TrimVolume {
        percent: values
            .get("trim_volume")
            .and_then(serde_json::Value::as_u64)
            .map_or(default.percent, |percent| percent.min(100) as u8),
        muted: values
            .get("trim_muted")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(default.muted),
    }
}

fn write_trim_volume(settings: &Path, volume: TrimVolume) -> Result<(), CoreError> {
    update_settings(settings, |values| {
        values.insert("trim_volume".to_string(), volume.percent.into());
        values.insert("trim_muted".to_string(), volume.muted.into());
    })
}

const STORE_UPDATE_VERSION_KEY: &str = "store_update_version";

fn activity_lock_path(settings: &Path) -> PathBuf {
    settings.with_file_name("activity.lock")
}

fn store_update_version_in(values: &Settings) -> Option<String> {
    values
        .get(STORE_UPDATE_VERSION_KEY)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
}

fn read_store_update_version(settings: &Path) -> Option<String> {
    store_update_version_in(&read_settings(settings))
}

fn write_store_update_version(settings: &Path, version: Option<&str>) -> Result<(), CoreError> {
    update_settings(settings, |values| match version {
        Some(version) => {
            values.insert(STORE_UPDATE_VERSION_KEY.to_string(), version.into());
        }
        None => {
            values.remove(STORE_UPDATE_VERSION_KEY);
        }
    })
}

/// Version recorded before the last Store update install started.
pub fn load_store_update_version() -> Option<String> {
    settings_file().and_then(|path| read_store_update_version(&path))
}

fn clear_stale_store_update_version_at(settings: &Path, current: &str) {
    // An installer holds the exclusive activity lock and needs the record; shared locks let
    // stale cleanup coexist with encoders without making another window report busy.
    let Ok(_lock) = ActivityLock::try_shared_at(&activity_lock_path(settings)) else {
        return;
    };
    let _ = modify_settings(settings, |values| {
        if store_update_version_in(values).as_deref() == Some(current) {
            values.remove(STORE_UPDATE_VERSION_KEY);
        }
    });
}

fn take_store_update_version_at(settings: &Path, current: &str) -> Option<String> {
    let recorded = read_store_update_version(settings)?;
    if !store_update_version_changed(Some(&recorded), current) {
        clear_stale_store_update_version_at(settings, current);
        return None;
    }
    let taken = modify_settings(settings, |values| {
        if store_update_version_in(values).as_deref() == Some(recorded.as_str()) {
            values.remove(STORE_UPDATE_VERSION_KEY);
            true
        } else {
            false
        }
    })
    .ok()?;
    taken.then_some(recorded)
}

/// Reads the version recorded before an in-app Store update install.
///
/// Returns it once when it differs from `current` (the app updated) and clears it so the
/// `Updated to` notice appears only once. A record matching `current` produces no notice: it is
/// kept while another window holds the exclusive activity lock for a pending install, and stale
/// cleanup takes a shared activity lock so an installer's exclusive lock prevents it while encoder
/// shared locks coexist.
pub fn take_store_update_version(current: &str) -> Option<String> {
    settings_file().and_then(|path| take_store_update_version_at(&path, current))
}

/// Records the running version right before requesting a Store update install.
pub fn remember_store_update_version(version: &str) -> Result<(), CoreError> {
    settings_file().map_or(Ok(()), |path| {
        write_store_update_version(&path, Some(version))
    })
}

fn clear_store_update_version_at(settings: &Path, version: &str) -> Result<(), CoreError> {
    if read_store_update_version(settings).as_deref() != Some(version) {
        return Ok(());
    }
    modify_settings(settings, |values| {
        if store_update_version_in(values).as_deref() == Some(version) {
            values.remove(STORE_UPDATE_VERSION_KEY);
        }
    })?;
    Ok(())
}

/// Clears the record written for `version`, keeping other settings and any other version's record.
pub fn clear_store_update_version(version: &str) -> Result<(), CoreError> {
    let Some(path) = settings_file() else {
        return Ok(());
    };
    clear_store_update_version_at(&path, version)
}

/// Whether a Store restart really moved from the version recorded before installing.
pub fn store_update_version_changed(recorded: Option<&str>, current: &str) -> bool {
    recorded.is_some_and(|recorded| !recorded.is_empty() && recorded != current)
}

/// Volume last used in the Trim preview.
pub fn load_trim_volume() -> TrimVolume {
    settings_file().map_or_else(TrimVolume::default, |path| read_trim_volume(&path))
}

/// Remembers the Trim preview volume for later GUI runs (best effort).
pub fn remember_trim_volume(volume: TrimVolume) -> Result<(), CoreError> {
    settings_file().map_or(Ok(()), |path| write_trim_volume(&path, volume))
}

/// How long a star count is reused. GitHub allows 60 anonymous requests an hour per address, and
/// the update check needs them too.
const STARS_MAX_AGE_SECONDS: u64 = 6 * 60 * 60;

fn read_repo_stars(settings: &Path, now: u64) -> (Option<u64>, bool) {
    let values = read_settings(settings);
    let number = |key: &str| values.get(key).and_then(serde_json::Value::as_u64);
    let stars = number("github_stars");
    let fresh = number("github_stars_checked")
        .and_then(|checked| now.checked_sub(checked))
        .is_some_and(|age| age < STARS_MAX_AGE_SECONDS);
    (stars, stars.is_some() && fresh)
}

fn write_repo_stars(settings: &Path, stars: u64, now: u64) -> Result<(), CoreError> {
    update_settings(settings, |values| {
        values.insert("github_stars".to_string(), stars.into());
        values.insert("github_stars_checked".to_string(), now.into());
    })
}

fn unix_time() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

/// Star count from an earlier run, and whether it is recent enough to use without asking GitHub.
pub fn load_repo_stars() -> (Option<u64>, bool) {
    settings_file().map_or((None, false), |path| read_repo_stars(&path, unix_time()))
}

/// Remembers the star count for later GUI runs (best effort).
pub fn remember_repo_stars(stars: u64) -> Result<(), CoreError> {
    settings_file().map_or(Ok(()), |path| write_repo_stars(&path, stars, unix_time()))
}

/// Folder last chosen in the GUI Save dialog; ignored when it no longer exists.
pub fn load_default_output_dir() -> Option<PathBuf> {
    settings_file().and_then(|path| read_default_output_dir(&path))
}

/// Remembers the folder of a Save-to path for later GUI runs (best effort).
pub fn remember_output_dir(output: &Path) -> Result<(), CoreError> {
    let Some(dir) = output.parent().filter(|dir| !dir.as_os_str().is_empty()) else {
        return Ok(());
    };
    let Some(settings) = settings_file() else {
        return Ok(());
    };
    write_default_output_dir(&settings, dir)
}

/// Removes an unfinished output; retries briefly because FFmpeg may still hold the handle.
pub fn remove_partial_output(path: &Path) {
    if path.as_os_str().is_empty() {
        return;
    }
    for _ in 0..20 {
        match fs::remove_file(path) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Finds `ffmpeg.exe` beside the executable, else on `PATH`.
pub fn find_ffmpeg() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if let Some(ffmpeg) = find_ffmpeg_beside(&exe_dir) {
        return Some(ffmpeg);
    }
    probe_binary("ffmpeg")?;
    Some(PathBuf::from("ffmpeg"))
}

/// Checks a specific directory for `ffmpeg.exe`.
pub fn find_ffmpeg_beside(dir: &Path) -> Option<PathBuf> {
    let ffmpeg = dir.join("ffmpeg.exe");
    ffmpeg.is_file().then_some(ffmpeg)
}

fn probe_binary(name: &str) -> Option<()> {
    let mut command = hidden_command(OsStr::new(name));
    command
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .status()
        .ok()
        .filter(ExitStatus::success)
        .map(|_| ())
}

/// Input metadata read from the single `ffmpeg -hide_banner -i` probe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoInfo {
    pub duration: f64,
    pub resolution: Option<(u32, u32)>,
}

/// Reads the duration and video resolution from `ffmpeg -i` output.
pub fn get_video_info(ffmpeg: &Path, input: &Path) -> Result<VideoInfo, CoreError> {
    let output = hidden_command(ffmpeg)
        .args(["-hide_banner", "-i"])
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    if let Some(duration) = parse_duration_line(&stderr)
        && duration.is_finite()
        && duration > 0.0
    {
        return Ok(VideoInfo {
            duration,
            resolution: parse_video_resolution(&stderr),
        });
    }
    let tail: String = stderr
        .trim()
        .chars()
        .rev()
        .take(600)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    Err(CoreError::ProbeFailed(tail))
}

/// Reads the duration from `ffmpeg -i` output (`Duration: HH:MM:SS.cc`).
pub fn get_video_duration(ffmpeg: &Path, input: &Path) -> Result<f64, CoreError> {
    get_video_info(ffmpeg, input).map(|info| info.duration)
}

/// Parses the video stream FFmpeg would choose without `-map` from `ffmpeg -i` metadata.
///
/// FFmpeg 9.1 `map_auto_video` scores input video streams by
/// `width * height + 5_000_000 * default_disposition` (new-packet events are equal for
/// probed regular streams) and treats an attached picture as score 1. Only trimmed
/// `Stream #` lines inside an `Input #` section are considered, skipping
/// `(attached pic)`.
pub fn parse_video_resolution(text: &str) -> Option<(u32, u32)> {
    const DEFAULT_DISPOSITION_BONUS: u64 = 5_000_000;
    let mut in_input = false;
    let mut best: Option<((u32, u32), u64)> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("Input #") {
            in_input = true;
            continue;
        }
        if trimmed.starts_with("Output #") {
            in_input = false;
            continue;
        }
        if !in_input || !trimmed.starts_with("Stream #") || trimmed.contains("(attached pic)") {
            continue;
        }
        let Some((_, video)) = trimmed.split_once(": Video:") else {
            continue;
        };
        let Some(resolution) = parse_resolution_token(video) else {
            continue;
        };
        let score = u64::from(resolution.0) * u64::from(resolution.1)
            + if trimmed.contains("(default)") {
                DEFAULT_DISPOSITION_BONUS
            } else {
                0
            };
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((resolution, score));
        }
    }
    best.map(|(resolution, _)| resolution)
}

fn parse_resolution_token(text: &str) -> Option<(u32, u32)> {
    for token in text.split(|character: char| character.is_whitespace() || character == ',') {
        let Some((width, height)) = token.split_once('x') else {
            continue;
        };
        if !width.is_empty()
            && !height.is_empty()
            && width.bytes().all(|byte| byte.is_ascii_digit())
            && height.bytes().all(|byte| byte.is_ascii_digit())
            && let (Ok(width), Ok(height)) = (width.parse::<u32>(), height.parse::<u32>())
            && width > 0
            && height > 0
        {
            return Some((width, height));
        }
    }
    None
}

/// Parses the first `Duration: HH:MM:SS.ss` line from FFmpeg metadata output.
pub fn parse_duration_line(text: &str) -> Option<f64> {
    for line in text.lines() {
        let Some(index) = line.find("Duration:") else {
            continue;
        };
        let rest = line[index + "Duration:".len()..].trim_start();
        let token = rest.split(',').next()?.trim();
        let parts: Vec<&str> = token.split(':').collect();
        if parts.len() == 3 {
            let hours = parts[0].parse::<f64>().ok()?;
            let minutes = parts[1].parse::<f64>().ok()?;
            let seconds = parts[2].parse::<f64>().ok()?;
            return Some(hours * 3600.0 + minutes * 60.0 + seconds);
        }
    }
    None
}

pub fn detect_h264_encoder(ffmpeg: &Path) -> Encoder {
    let forced =
        env_flag("BORNCOMPRESS_ENCODER", "BORNCODE_ENCODER").unwrap_or_else(|| "auto".to_string());
    detect_h264_encoder_with(ffmpeg, &forced)
}

/// Reads a new env var, falling back to the legacy name.
pub fn env_flag(primary: &str, legacy: &str) -> Option<String> {
    std::env::var(primary)
        .ok()
        .or_else(|| std::env::var(legacy).ok())
}

pub fn detect_h264_encoder_with(ffmpeg: &Path, forced: &str) -> Encoder {
    match forced.to_ascii_lowercase().as_str() {
        "nvenc" | "h264_nvenc" => return Encoder::Nvenc,
        "x264" | "libx264" => return Encoder::X264,
        _ => {}
    }
    if let Some(cached) = encoder_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(ffmpeg)
    {
        return *cached;
    }
    let encoder = if nvenc_probe_succeeds(ffmpeg) {
        Encoder::Nvenc
    } else {
        Encoder::X264
    };
    encoder_cache()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(ffmpeg.to_path_buf(), encoder);
    encoder
}

fn encoder_cache() -> &'static Mutex<HashMap<PathBuf, Encoder>> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Encoder>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn nvenc_probe_succeeds(ffmpeg: &Path) -> bool {
    let mut command = hidden_command(ffmpeg);
    command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=black:s=256x144:r=1",
            "-frames:v",
            "1",
            "-c:v",
            "h264_nvenc",
            "-preset",
            "p1",
            "-rc",
            "vbr",
            "-tune",
            "hq",
            "-multipass",
            "fullres",
            "-f",
            "null",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

pub fn build_ffmpeg_command(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    duration: f64,
    options: &EncodeOptions,
    trim: Option<TrimRange>,
) -> Result<CommandPlan, CoreError> {
    let video_kbps = calculate_video_bitrate(duration, options.target_mb, options.audio_kbps);
    if video_kbps <= 0.0 {
        return Err(CoreError::TooLong);
    }
    let bitrate = format!("{}k", video_kbps.trunc() as i64);
    let large_x264 = is_large_x264(options);
    let caps = if large_x264 {
        large_x264_caps(
            options.cpus,
            options.resolution.map_or(0, |(_, height)| height),
        )
    } else {
        LargeX264Caps::default()
    };
    let mut command: Vec<OsString> = Vec::new();
    command.push(ffmpeg.as_os_str().to_owned());
    command.push("-y".into());
    if let Some(trim) = trim {
        let start = format!("{:.3}", trim.start.max(0.0));
        command.push("-ss".into());
        command.push(start.into());
    }
    if let Some(threads) = caps.decoder_threads {
        command.extend(["-threads", threads].map(OsString::from));
    }
    command.push("-i".into());
    command.push(input.as_os_str().to_owned());
    if let Some(trim) = trim {
        let duration = format!("{:.3}", trim.duration());
        command.push("-t".into());
        command.push(duration.into());
    }
    match options.encoder {
        Encoder::Nvenc => command.extend(
            [
                "-c:v",
                "h264_nvenc",
                "-preset",
                "p1",
                "-rc",
                "vbr",
                "-tune",
                "hq",
                "-multipass",
                "fullres",
                "-b:v",
                bitrate.as_str(),
            ]
            .map(OsString::from),
        ),
        Encoder::X264 => {
            command.extend(
                [
                    "-c:v",
                    "libx264",
                    "-preset",
                    "faster",
                    "-b:v",
                    bitrate.as_str(),
                ]
                .map(OsString::from),
            );
            if large_x264 {
                if let Some(threads) = caps.encoder_threads {
                    command.extend(["-threads", threads].map(OsString::from));
                }
                command.extend(["-rc-lookahead", LARGE_X264_LOOKAHEAD].map(OsString::from));
            }
        }
    }
    command.extend(["-fps_mode", "passthrough"].map(OsString::from));
    command.extend(["-pix_fmt", "yuv420p"].map(OsString::from));
    command.extend(["-c:a", "aac", "-b:a"].map(OsString::from));
    command.push(format!("{}k", options.audio_kbps).into());
    command.push(output.as_os_str().to_owned());
    Ok(CommandPlan {
        command,
        video_kbps,
    })
}

/// Copies an already-small MP4 unchanged, or remuxes other containers into MP4.
pub fn copy_or_remux(ffmpeg: &Path, input: &Path, output: &Path) -> bool {
    let is_mp4 = input
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"));
    if is_mp4 {
        return fs::copy(input, output).is_ok();
    }
    let result = hidden_command(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
        .arg(input)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(output)
        .stdin(Stdio::null())
        .output();
    let ok = matches!(result, Ok(output) if output.status.success())
        && fs::metadata(output).is_ok_and(|meta| meta.len() <= MAX_OUTPUT_BYTES);
    if !ok {
        remove_partial_output(output);
    }
    ok
}

pub fn same_file_path(input: &Path, output: &Path) -> bool {
    if input == output {
        return true;
    }
    match (fs::canonicalize(input), fs::canonicalize(output)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Extracts one JPEG preview frame at `time_secs` for the trim view.
pub fn extract_frame(
    ffmpeg: &Path,
    input: &Path,
    time_secs: f64,
    output: &Path,
    filter: &str,
) -> Result<(), CoreError> {
    let seek = format!("{:.3}", time_secs.max(0.0));
    let output_result = hidden_command(ffmpeg)
        .args(["-y", "-hide_banner", "-loglevel", "error", "-ss"])
        .arg(&seek)
        .arg("-i")
        .arg(input)
        .args(["-frames:v", "1", "-vf", filter, "-q:v", "4"])
        .arg(output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()?;
    if output_result.status.success() && output.is_file() {
        Ok(())
    } else {
        let details = String::from_utf8_lossy(&output_result.stderr)
            .trim()
            .to_string();
        Err(CoreError::FfmpegFailed {
            code: output_result.status.code(),
            details,
        })
    }
}

/// One compression request, able to rebuild its command when a result is too large.
#[derive(Clone, Debug)]
pub struct EncodeJob {
    pub ffmpeg: PathBuf,
    pub input: PathBuf,
    pub output: PathBuf,
    pub duration: f64,
    pub options: EncodeOptions,
    pub trim: Option<TrimRange>,
}

impl EncodeJob {
    pub fn plan(&self) -> Result<CommandPlan, CoreError> {
        build_ffmpeg_command(
            &self.ffmpeg,
            &self.input,
            &self.output,
            self.duration,
            &self.options,
            self.trim,
        )
    }

    /// Encodes, retrying until the output is within `MAX_OUTPUT_BYTES`.
    ///
    /// NVENC overshoot is retried with x264 at the same target; x264 overshoot lowers the target.
    pub fn run(&self, cancel: &CancelFlag, mut on_progress: impl FnMut(u32)) -> RunOutcome {
        let mut job = self.clone();
        for _ in 0..MAX_ENCODE_ATTEMPTS {
            let plan = match job.plan() {
                Ok(plan) => plan,
                Err(error) => {
                    return RunOutcome::Failed {
                        code: None,
                        details: error.to_string(),
                    };
                }
            };
            let outcome = run_ffmpeg(
                &plan.command,
                &job.output,
                job.duration,
                cancel,
                &mut on_progress,
            );
            if !matches!(outcome, RunOutcome::Done { .. }) {
                return outcome;
            }
            let bytes = match fs::metadata(&job.output) {
                Ok(meta) => meta.len(),
                Err(error) => {
                    return RunOutcome::Failed {
                        code: None,
                        details: error.to_string(),
                    };
                }
            };
            if bytes <= MAX_OUTPUT_BYTES {
                return outcome;
            }
            remove_partial_output(&job.output);
            match job.options.encoder {
                Encoder::Nvenc => job.options.encoder = Encoder::X264,
                Encoder::X264 => {
                    job.options.target_mb *= RETRY_MARGIN * MAX_OUTPUT_BYTES as f64 / bytes as f64;
                }
            }
        }
        RunOutcome::Failed {
            code: None,
            details: "Output stayed over 19 MB.".to_string(),
        }
    }
}

/// Runs FFmpeg, parses progress from stderr, and cleans up partial output on failure/cancel.
pub fn run_ffmpeg(
    command: &[OsString],
    output: &Path,
    duration: f64,
    cancel: &CancelFlag,
    mut on_progress: impl FnMut(u32),
) -> RunOutcome {
    if cancel.is_cancelled() {
        return RunOutcome::Cancelled;
    }
    let Some((program, args)) = command.split_first() else {
        return RunOutcome::Failed {
            code: None,
            details: "Empty FFmpeg command".to_string(),
        };
    };
    let mut child = match hidden_command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            return RunOutcome::Failed {
                code: None,
                details: error.to_string(),
            };
        }
    };
    let Some(stderr) = child.stderr.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return RunOutcome::Failed {
            code: None,
            details: "FFmpeg stderr pipe unavailable".to_string(),
        };
    };

    let child = Arc::new(Mutex::new(child));
    let finished = Arc::new(AtomicBool::new(false));
    let watcher = {
        let child = Arc::clone(&child);
        let finished = Arc::clone(&finished);
        let cancel = cancel.clone();
        thread::spawn(move || {
            while !finished.load(Ordering::SeqCst) {
                if cancel.is_cancelled() {
                    let mut guard = child.lock().unwrap_or_else(|error| error.into_inner());
                    let _ = guard.kill();
                    return;
                }
                thread::sleep(Duration::from_millis(25));
            }
        })
    };

    let mut reader = BufReader::new(stderr);
    let mut line = Vec::new();
    let mut tail: Vec<u8> = Vec::new();
    let mut last_percent: Option<u32> = None;
    // FFmpeg separates progress updates with '\r' and log lines with '\n'.
    let mut handle_line = |segment: &[u8]| {
        if segment.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(segment);
        if let Some(seconds) = parse_ffmpeg_time(&text)
            && duration > 0.0
        {
            let percent = ((seconds / duration) * 100.0).clamp(0.0, 100.0) as u32;
            if last_percent != Some(percent) {
                last_percent = Some(percent);
                on_progress(percent);
            }
        }
        tail.extend_from_slice(segment);
        tail.push(b'\n');
        if tail.len() > MAX_DETAILS_BYTES {
            let excess = tail.len() - MAX_DETAILS_BYTES;
            tail.drain(..excess);
        }
    };
    loop {
        line.clear();
        match reader.read_until(b'\r', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                for segment in line.split(|&byte| byte == b'\n') {
                    handle_line(segment);
                }
            }
        }
    }
    // Flush a final chunk that did not end in '\r'.
    for segment in line.split(|&byte| byte == b'\n') {
        handle_line(segment);
    }

    finished.store(true, Ordering::SeqCst);
    let _ = watcher.join();
    let status = {
        let mut guard = child.lock().unwrap_or_else(|error| error.into_inner());
        guard.wait()
    };

    if cancel.is_cancelled() {
        remove_partial_output(output);
        return RunOutcome::Cancelled;
    }

    let details = String::from_utf8_lossy(&tail).trim().to_string();
    match status {
        Ok(status) if status.success() => match fs::metadata(output) {
            Ok(meta) => RunOutcome::Done {
                size_mb: meta.len() as f64 / (1024.0 * 1024.0),
            },
            Err(error) => {
                remove_partial_output(output);
                RunOutcome::Failed {
                    code: status.code(),
                    details: format!("Output file missing after encode: {error}"),
                }
            }
        },
        Ok(status) => {
            remove_partial_output(output);
            RunOutcome::Failed {
                code: status.code(),
                details,
            }
        }
        Err(error) => {
            remove_partial_output(output);
            RunOutcome::Failed {
                code: None,
                details: error.to_string(),
            }
        }
    }
}

fn hidden_command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {expected} ± {tolerance}, got {actual}"
        );
    }

    #[test]
    fn bitrate_matches_python_examples() {
        approx(
            calculate_video_bitrate(60.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS),
            2261.3333,
            0.001,
        );
        approx(
            calculate_video_bitrate(30.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS),
            4650.6667,
            0.001,
        );
        assert!(calculate_video_bitrate(1200.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS) < 0.0);
        assert!(calculate_video_bitrate(10000.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS) < 0.0);
        approx(
            calculate_video_bitrate(60.0, 25.0, AUDIO_BITRATE_KBPS),
            (25.0 * 8.0 * 1024.0) / 60.0 - 128.0,
            0.001,
        );
        approx(
            calculate_video_bitrate(60.0, TARGET_FILESIZE_MB, 192),
            (TARGET_FILESIZE_MB * 8.0 * 1024.0) / 60.0 - 192.0,
            0.001,
        );
    }

    #[test]
    fn bitrate_ranges_by_duration() {
        for (duration, low, high) in [
            (30.0, 4500.0, 4800.0),
            (60.0, 2200.0, 2350.0),
            (120.0, 1000.0, 1130.0),
            (300.0, 320.0, 380.0),
            (600.0, 95.0, 130.0),
        ] {
            let value = calculate_video_bitrate(duration, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS);
            assert!(value >= low && value <= high, "{duration}s -> {value}");
        }
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(45.0), "45 sec");
        assert_eq!(format_duration(125.0), "2 min 5 sec");
        assert_eq!(format_duration(3723.0), "1 h 2 min");
    }

    #[test]
    fn parses_progress_times() {
        approx(
            parse_ffmpeg_time("frame=  100 fps= 25 time=00:01:05.04 bitrate= 900kbits/s").unwrap(),
            65.04,
            0.001,
        );
        approx(
            parse_ffmpeg_time("time=01:30.5 bitrate= 500kbits/s").unwrap(),
            90.5,
            0.001,
        );
        approx(
            parse_ffmpeg_time("time=45.2 bitrate= 500kbits/s").unwrap(),
            45.2,
            0.001,
        );
        approx(
            parse_ffmpeg_time("time=01:02:03.5 speed=1.2x").unwrap(),
            3723.5,
            0.001,
        );
        assert_eq!(parse_ffmpeg_time("Stream #0:0: Video: h264, yuv420p"), None);
        assert_eq!(parse_ffmpeg_time(""), None);
        assert_eq!(parse_ffmpeg_time("time=abc time=1.5"), Some(1.5));
        assert_eq!(parse_ffmpeg_time("time=.:."), None);
    }

    #[test]
    fn string_cases_match_the_python_recording() {
        let raw = include_str!("../tests/cases.jsonl");
        let mut total = 0;
        let mut string_cases = 0;
        for line in raw.lines().filter(|line| !line.trim().is_empty()) {
            total += 1;
            let case: serde_json::Value = serde_json::from_str(line).unwrap();
            let Some(input) = case["args"][0].as_str() else {
                continue;
            };
            string_cases += 1;
            let expected = if case.get("error").is_some() {
                // The Python version raises on malformed numbers; a real FFmpeg line is ignored.
                None
            } else {
                match case.get("ok") {
                    Some(serde_json::Value::Number(number)) => number.as_f64(),
                    Some(serde_json::Value::Object(map)) => map
                        .get("$float")
                        .and_then(serde_json::Value::as_str)
                        .and_then(|text| text.parse::<f64>().ok()),
                    _ => None,
                }
            };
            let actual = parse_ffmpeg_time(input);
            match (actual, expected) {
                (Some(a), Some(e)) => approx(a, e, 1e-9),
                (None, None) => {}
                other => panic!("case {input:?}: {other:?}"),
            }
        }
        assert_eq!(total, 43);
        assert!(
            string_cases >= 30,
            "expected most recorded cases to be strings"
        );
    }

    #[test]
    fn build_command_x264_structure() {
        let plan = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            60.0,
            &EncodeOptions::default(),
            None,
        )
        .unwrap();
        let command: Vec<String> = plan
            .command
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let expected_kbps =
            calculate_video_bitrate(60.0, TARGET_FILESIZE_MB, AUDIO_BITRATE_KBPS).trunc() as i64;
        assert_eq!(command[0], "ffmpeg");
        assert!(command.contains(&"in.mp4".to_string()));
        assert_eq!(command.last().unwrap(), "out.mp4");
        assert!(command.contains(&"libx264".to_string()));
        let preset = command.iter().position(|arg| arg == "-preset").unwrap();
        assert_eq!(command[preset + 1], "faster");
        assert!(command.contains(&format!("{expected_kbps}k")));
        let fps_mode = command.iter().position(|arg| arg == "-fps_mode").unwrap();
        assert_eq!(command[fps_mode + 1], "passthrough");
        let pix_fmt = command.iter().position(|arg| arg == "-pix_fmt").unwrap();
        assert_eq!(command[pix_fmt + 1], "yuv420p");
        assert!(!command.contains(&"-threads".to_string()));
        assert!(!command.contains(&"-rc-lookahead".to_string()));
    }

    #[test]
    fn build_command_large_x264_limits_threads_and_lookahead() {
        let options = EncodeOptions {
            resolution: Some((3840, 2160)),
            cpus: Some(12),
            ..EncodeOptions::default()
        };
        let plan = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            60.0,
            &options,
            None,
        )
        .unwrap();
        let command: Vec<String> = plan
            .command
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let input = command.iter().position(|arg| arg == "-i").unwrap();
        let threads: Vec<usize> = command
            .iter()
            .enumerate()
            .filter_map(|(index, arg)| (arg == "-threads").then_some(index))
            .collect();
        assert_eq!(threads.len(), 2);
        assert_eq!(command[threads[0] + 1], "8");
        assert!(threads[0] < input);
        assert_eq!(command[threads[1] + 1], "12");
        assert!(threads[1] > input);
        let lookahead = command
            .iter()
            .position(|arg| arg == "-rc-lookahead")
            .unwrap();
        assert_eq!(command[lookahead + 1], "15");
        assert!(lookahead > input);
        let preset = command.iter().position(|arg| arg == "-preset").unwrap();
        assert_eq!(command[preset + 1], "faster");
    }

    #[test]
    fn large_x264_caps_only_lower_automatic_threads() {
        let expected = [
            (Some(2), None, None),
            (Some(4), None, None),
            (Some(6), None, None),
            (Some(8), Some("8"), None),
            (Some(12), Some("8"), Some("12")),
            (Some(16), Some("8"), Some("12")),
            (None, None, None),
        ];
        for (cpus, decoder, encoder) in expected {
            assert_eq!(
                large_x264_caps(cpus, 2160),
                LargeX264Caps {
                    decoder_threads: decoder,
                    encoder_threads: encoder,
                },
                "cpus={cpus:?}"
            );
        }
        // FFmpeg slice decoding and x264 also clamp automatic threads by height.
        assert_eq!(large_x264_caps(Some(12), 112), LargeX264Caps::default());
        assert_eq!(
            large_x264_caps(Some(12), 400),
            LargeX264Caps {
                decoder_threads: Some("8"),
                encoder_threads: None,
            }
        );
    }

    #[test]
    fn build_command_large_x264_lookahead_always_and_threads_only_when_lowering() {
        let command = |cpus| {
            build_ffmpeg_command(
                Path::new("ffmpeg"),
                Path::new("in.mp4"),
                Path::new("out.mp4"),
                60.0,
                &EncodeOptions {
                    resolution: Some((3840, 2160)),
                    cpus,
                    ..EncodeOptions::default()
                },
                None,
            )
            .unwrap()
            .command
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
        };
        let low = command(Some(4));
        assert!(!low.contains(&"-threads".to_string()));
        assert!(low.contains(&"-rc-lookahead".to_string()));
        let low_lookahead = low.iter().position(|arg| arg == "-rc-lookahead").unwrap();
        assert_eq!(low[low_lookahead + 1], "15");
        let unknown = command(None);
        assert!(!unknown.contains(&"-threads".to_string()));
        assert!(unknown.contains(&"-rc-lookahead".to_string()));
        let eight = command(Some(8));
        let threads: Vec<_> = eight
            .iter()
            .enumerate()
            .filter_map(|(index, arg)| (arg == "-threads").then_some(index))
            .collect();
        assert_eq!(threads.len(), 1);
        assert_eq!(eight[threads[0] + 1], "8");
        assert!(threads[0] < eight.iter().position(|arg| arg == "-i").unwrap());
        assert!(eight.contains(&"-rc-lookahead".to_string()));
        let twelve = command(Some(12));
        let threads = twelve.iter().filter(|arg| *arg == "-threads").count();
        assert_eq!(threads, 2);
    }

    #[test]
    fn large_x264_limits_apply_only_to_4k_x264() {
        let command = |encoder: Encoder, resolution: Option<(u32, u32)>| {
            build_ffmpeg_command(
                Path::new("ffmpeg"),
                Path::new("in.mp4"),
                Path::new("out.mp4"),
                60.0,
                &EncodeOptions {
                    encoder,
                    resolution,
                    cpus: Some(12),
                    ..EncodeOptions::default()
                },
                None,
            )
            .unwrap()
            .command
            .into_iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
        };
        let default_x264 = command(Encoder::X264, None);
        assert!(!default_x264.contains(&"-threads".to_string()));
        assert!(!default_x264.contains(&"-rc-lookahead".to_string()));
        for resolution in [
            Some((1920, 1080)),
            Some((2560, 1440)),
            Some((1440, 2560)),
            None,
        ] {
            assert_eq!(
                command(Encoder::X264, resolution),
                default_x264,
                "resolution={resolution:?}"
            );
        }
        for resolution in [
            Some((3840, 2160)),
            Some((2160, 3840)),
            Some((4096, 2160)),
            Some((3840, 1600)),
        ] {
            let limited = command(Encoder::X264, resolution);
            assert_ne!(limited, default_x264, "resolution={resolution:?}");
            let threads: Vec<_> = limited
                .iter()
                .enumerate()
                .filter(|&(_, arg)| arg == "-threads")
                .map(|(index, _)| limited[index + 1].as_str())
                .collect();
            assert_eq!(threads, vec!["8", "12"], "resolution={resolution:?}");
            let lookahead = limited
                .iter()
                .position(|arg| arg == "-rc-lookahead")
                .expect("4K x264 command has a lookahead");
            assert_eq!(limited[lookahead + 1], "15", "resolution={resolution:?}");
        }
        let default_nvenc = command(Encoder::Nvenc, None);
        for resolution in [
            Some((1920, 1080)),
            Some((2560, 1440)),
            Some((3840, 2160)),
            Some((4096, 2160)),
            Some((2160, 3840)),
            Some((3840, 1600)),
            None,
        ] {
            assert_eq!(
                command(Encoder::Nvenc, resolution),
                default_nvenc,
                "resolution={resolution:?}"
            );
        }
    }

    #[test]
    fn parses_video_resolution_from_ffmpeg_metadata() {
        let header = "Input #0, mov,mp4, from 'in.mp4':\n  Duration: 00:00:04.00, start: 0.0, bitrate: 100 kb/s\n";
        let h264 = format!(
            "{header}  Stream #0:0[0x1](und): Video: h264 (avc1 / 0x31637661), yuv420p(progressive), 3840x2160 [SAR 1:1 DAR 16:9], 78849 kb/s, 30 fps\n"
        );
        assert_eq!(parse_video_resolution(&h264), Some((3840, 2160)));
        let hevc = format!(
            "{header}  Stream #0:0(und): Video: hevc (Main 10), yuv420p10le(tv), 3840x2160, 33536 kb/s, 30 fps\n"
        );
        assert_eq!(parse_video_resolution(&hevc), Some((3840, 2160)));
        let audio = format!(
            "{header}  Stream #0:1(und): Audio: aac (LC), 44100 Hz, mono, fltp, 128 kb/s\n"
        );
        assert_eq!(parse_video_resolution(&audio), None);
        assert_eq!(parse_video_resolution(""), None);
    }

    #[test]
    fn video_resolution_picks_highest_pixel_count_in_input_section() {
        let text = "Input #0, mov,mp4, from 'in.mp4':\n  Duration: 00:00:04.00, start: 0.0, bitrate: 100 kb/s\n  Stream #0:0[0x1](und): Video: h264 (avc1 / 0x31637661), yuv420p, 1280x720, 30 fps\n  Stream #0:1[0x2](und): Video: h264 (High), yuv420p, 2560x1440, 30 fps\n";
        assert_eq!(parse_video_resolution(text), Some((2560, 1440)));
    }

    #[test]
    fn video_resolution_prefers_default_disposition_like_ffmpeg() {
        let text = "Input #0, mov,mp4, from 'in.mp4':\n  Stream #0:0(und): Video: h264, yuv420p, 1280x720, 30 fps (default)\n  Stream #0:1(und): Video: h264, yuv420p, 2560x1440, 30 fps\n";
        assert_eq!(parse_video_resolution(text), Some((1280, 720)));
        let text = "Input #0, mov,mp4, from 'in.mp4':\n  Stream #0:0(und): Video: h264, yuv420p, 1280x720, 30 fps\n  Stream #0:1(und): Video: h264, yuv420p, 2560x1440, 30 fps (default)\n";
        assert_eq!(parse_video_resolution(text), Some((2560, 1440)));
    }

    #[test]
    fn video_resolution_ignores_title_output_and_attached_picture() {
        let text = "Input #0, mov,mp4, from 'in.mp4':\n    title           : Video: 4000x3000\n    comment         : Stream #0:0: Video: 4000x3000\n  Stream #0:0[0x1](und): Video: h264, yuv420p, 1920x1080, 30 fps\n  Stream #0:1[0x2](und): Video: mjpeg, yuvj420p, 4000x3000, 30 fps (default) (attached pic)\nOutput #0, mp4, from 'out.mp4':\n  Stream #0:0: Video: h264, yuv420p, 7680x4320, 30 fps\n";
        assert_eq!(parse_video_resolution(text), Some((1920, 1080)));
    }

    #[test]
    fn video_resolution_skips_attached_picture_and_hex_tags() {
        let text = "Input #0, mov,mp4, from 'in.mp4':\n  Stream #0:0[0x1](und): Video: mjpeg (avc1 / 0x31637661), yuvj420p, 4000x3000, 30 fps (attached pic)\n  Stream #0:1[0x2](und): Video: h264 (avc1 / 0x31637661), yuv420p, 1280x720, 30 fps\n";
        assert_eq!(parse_video_resolution(text), Some((1280, 720)));
    }

    #[test]
    fn build_command_nvenc_structure() {
        let options = EncodeOptions {
            encoder: Encoder::Nvenc,
            ..EncodeOptions::default()
        };
        let plan = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            60.0,
            &options,
            None,
        )
        .unwrap();
        let command: Vec<String> = plan
            .command
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(command.contains(&"h264_nvenc".to_string()));
        let preset = command.iter().position(|arg| arg == "-preset").unwrap();
        assert_eq!(command[preset + 1], "p1");
        let multipass = command.iter().position(|arg| arg == "-multipass").unwrap();
        assert_eq!(command[multipass + 1], "fullres");
        assert!(!command.contains(&"libx264".to_string()));
        let fps_mode = command.iter().position(|arg| arg == "-fps_mode").unwrap();
        assert_eq!(command[fps_mode + 1], "passthrough");
        assert!(command.contains(&"yuv420p".to_string()));
    }

    #[test]
    fn build_command_rejects_too_long_video() {
        let error = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            10000.0,
            &EncodeOptions::default(),
            None,
        )
        .unwrap_err();
        assert_eq!(error, CoreError::TooLong);
        assert!(error.to_string().contains("too long"));
    }

    #[test]
    fn build_command_accepts_custom_target_and_audio() {
        let options = EncodeOptions {
            target_mb: 25.0,
            audio_kbps: 192,
            ..EncodeOptions::default()
        };
        let plan = build_ffmpeg_command(
            Path::new("ffmpeg"),
            Path::new("in.mp4"),
            Path::new("out.mp4"),
            10.0,
            &options,
            Some(TrimRange {
                start: 12.5,
                end: 22.5,
            }),
        )
        .unwrap();
        let command: Vec<String> = plan
            .command
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        let expected = calculate_video_bitrate(10.0, 25.0, 192).trunc() as i64;
        assert!(command.contains(&format!("{expected}k")));
        assert!(command.contains(&"192k".to_string()));
        let ss = command.iter().position(|arg| arg == "-ss").unwrap();
        assert_eq!(command[ss + 1], "12.500");
        let input = command.iter().position(|arg| arg == "-i").unwrap();
        assert!(ss < input);
        let t = command.iter().position(|arg| arg == "-t").unwrap();
        assert_eq!(command[t + 1], "10.000");
        assert!(input < t);
    }

    #[test]
    fn parses_ffmpeg_duration_lines() {
        let text = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mp4':\n  Duration: 00:01:05.04, start: 0.000000, bitrate: 1234 kb/s";
        assert_eq!(parse_duration_line(text), Some(65.04));
        let long = "  Duration: 01:02:03.50, start: 0.0";
        assert_eq!(parse_duration_line(long), Some(3723.5));
        assert_eq!(parse_duration_line("  Duration: N/A, start: 0.0"), None);
        assert_eq!(parse_duration_line("no metadata"), None);
    }

    #[test]
    fn finds_ffmpeg_beside_executable() {
        let dir = temp_dir("discover");
        assert_eq!(find_ffmpeg_beside(&dir), None);
        let ffmpeg = dir.join("ffmpeg.exe");
        fs::write(&ffmpeg, b"fake").unwrap();
        assert_eq!(find_ffmpeg_beside(&dir), Some(ffmpeg));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encoder_override_skips_detection() {
        assert_eq!(
            detect_h264_encoder_with(Path::new("missing-ffmpeg"), "x264"),
            Encoder::X264
        );
        assert_eq!(
            detect_h264_encoder_with(Path::new("missing-ffmpeg"), "nvenc"),
            Encoder::Nvenc
        );
        assert_eq!(
            detect_h264_encoder_with(Path::new("missing-ffmpeg"), "auto"),
            Encoder::X264
        );
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "borncompress-core-{name}-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copy_threshold_and_mp4_copy() {
        let dir = temp_dir("copy");
        let small = dir.join("small.mp4");
        fs::write(&small, b"video-bytes").unwrap();
        assert!(should_copy_source(&small));
        let output = dir.join("out.mp4");
        assert!(copy_or_remux(Path::new("ffmpeg"), &small, &output));
        assert_eq!(fs::read(&output).unwrap(), b"video-bytes");

        let large = dir.join("large.mp4");
        let file = fs::File::create(&large).unwrap();
        file.set_len(COPY_MAX_BYTES + 1).unwrap();
        assert!(!should_copy_source(&large));
        assert!(!copy_or_remux(
            Path::new("missing-ffmpeg"),
            &dir.join("missing.mkv"),
            &dir.join("x.mp4")
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_remux_removes_partial_output() {
        let dir = temp_dir("remux");
        let input = dir.join("small.mkv");
        fs::write(&input, b"data").unwrap();
        let output = dir.join("out.mp4");
        fs::write(&output, b"partial").unwrap();
        assert!(!copy_or_remux(Path::new("missing-ffmpeg"), &input, &output));
        assert!(!output.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_partial_handles_missing_and_existing_files() {
        let dir = temp_dir("cleanup");
        remove_partial_output(&dir.join("missing.mp4"));
        let path = dir.join("partial.mp4");
        fs::write(&path, b"data").unwrap();
        remove_partial_output(&path);
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn target_and_output_name() {
        assert_eq!(TARGET_FILESIZE_MB, 17.5);
        assert_eq!(MAX_OUTPUT_BYTES, 19_000_000);
        assert_eq!(COPY_MAX_BYTES, MAX_OUTPUT_BYTES);
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), None),
            PathBuf::from(r"C:\videos\clip_compressed_19mb.mp4")
        );
        assert_eq!(
            default_output_path(Path::new("clip.mov"), None),
            PathBuf::from("clip_compressed_19mb.mp4")
        );
    }

    #[test]
    fn existing_outputs_get_the_next_free_number() {
        let dir = temp_dir("free-output");
        fs::create_dir_all(&dir).unwrap();
        let first = default_output_path(&dir.join("my.clip.mp4"), None);
        assert_eq!(free_output_path(&first), first);
        fs::write(&first, b"1").unwrap();
        let second = dir.join("my.clip_compressed_19mb_2.mp4");
        assert_eq!(free_output_path(&first), second);
        fs::write(&second, b"2").unwrap();
        let third = dir.join("my.clip_compressed_19mb_3.mp4");
        assert_eq!(free_output_path(&first), third);
        fs::remove_file(&second).unwrap();
        assert_eq!(free_output_path(&first), second);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_remember_output_dir_and_fallback() {
        let dir = temp_dir("settings");
        let settings = dir.join("nested").join("settings.json");
        let chosen = dir.join("exports");
        fs::create_dir_all(&chosen).unwrap();
        assert_eq!(read_default_output_dir(&settings), None);
        write_default_output_dir(&settings, &chosen).unwrap();
        assert_eq!(read_default_output_dir(&settings), Some(chosen.clone()));
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), Some(&chosen)),
            chosen.join("clip_compressed_19mb.mp4")
        );
        fs::remove_dir_all(&chosen).unwrap();
        assert_eq!(read_default_output_dir(&settings), None);
        assert_eq!(
            default_output_path(Path::new(r"C:\videos\clip.mp4"), Some(&chosen)),
            PathBuf::from(r"C:\videos\clip_compressed_19mb.mp4")
        );
        fs::write(&settings, b"not json").unwrap();
        assert_eq!(read_default_output_dir(&settings), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_keep_volume_and_output_dir_together() {
        let dir = temp_dir("settings-volume");
        let settings = dir.join("settings.json");
        assert_eq!(read_trim_volume(&settings), TrimVolume::default());
        let quiet = TrimVolume {
            percent: 35,
            muted: true,
        };
        write_default_output_dir(&settings, &dir).unwrap();
        write_trim_volume(&settings, quiet).unwrap();
        assert_eq!(read_default_output_dir(&settings), Some(dir.clone()));
        write_default_output_dir(&settings, &dir).unwrap();
        assert_eq!(read_trim_volume(&settings), quiet);
        fs::write(&settings, r#"{"trim_volume":900,"trim_muted":"yes"}"#).unwrap();
        assert_eq!(read_trim_volume(&settings), TrimVolume::default());
        fs::write(&settings, b"not json").unwrap();
        write_trim_volume(&settings, quiet).unwrap();
        assert_eq!(read_trim_volume(&settings), quiet);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_beside_the_video_keeps_the_remembered_folder() {
        let dir = temp_dir("settings-beside");
        let settings = dir.join("settings.json");
        assert!(!read_save_beside_video(&settings));
        write_default_output_dir(&settings, &dir).unwrap();
        write_save_beside_video(&settings, true).unwrap();
        assert!(read_save_beside_video(&settings));
        assert_eq!(read_default_output_dir(&settings), Some(dir.clone()));
        write_save_beside_video(&settings, false).unwrap();
        assert!(!read_save_beside_video(&settings));
        assert_eq!(read_default_output_dir(&settings), Some(dir.clone()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn activity_lock_shares_encoders_and_excludes_updates() {
        let dir = temp_dir("activity-lock");
        let lock = dir.join("activity.lock");

        // Two encoders can hold shared locks at the same time.
        let shared_one = ActivityLock::try_shared_at(&lock).unwrap();
        let shared_two = ActivityLock::try_shared_at(&lock).unwrap();
        assert!(matches!(
            ActivityLock::try_exclusive_at(&lock),
            Err(ActivityLockError::Busy)
        ));
        drop(shared_one);
        // The second shared lock still excludes an install.
        assert!(matches!(
            ActivityLock::try_exclusive_at(&lock),
            Err(ActivityLockError::Busy)
        ));
        drop(shared_two);

        // An exclusive lock blocks both new encoders and another install.
        let exclusive = ActivityLock::try_exclusive_at(&lock).unwrap();
        assert!(matches!(
            ActivityLock::try_shared_at(&lock),
            Err(ActivityLockError::Busy)
        ));
        assert!(matches!(
            ActivityLock::try_exclusive_at(&lock),
            Err(ActivityLockError::Busy)
        ));

        // Dropping releases the lock for the next holder.
        drop(exclusive);
        let shared_again = ActivityLock::try_shared_at(&lock).unwrap();
        drop(shared_again);
        let exclusive_again = ActivityLock::try_exclusive_at(&lock).unwrap();
        drop(exclusive_again);

        // A lock path that cannot be opened reports Unavailable.
        let blocker = dir.join("not-a-directory");
        fs::write(&blocker, b"x").unwrap();
        assert!(matches!(
            ActivityLock::try_shared_at(&blocker.join("activity.lock")),
            Err(ActivityLockError::Unavailable)
        ));
        assert!(matches!(
            ActivityLock::try_exclusive_at(&blocker.join("activity.lock")),
            Err(ActivityLockError::Unavailable)
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_remember_pending_store_update_version() {
        let dir = temp_dir("settings-store-update");
        let settings = dir.join("settings.json");
        write_default_output_dir(&settings, &dir).unwrap();
        assert_eq!(read_store_update_version(&settings), None);
        write_store_update_version(&settings, Some("1.5.15")).unwrap();
        assert_eq!(
            read_store_update_version(&settings).as_deref(),
            Some("1.5.15")
        );
        assert_eq!(read_default_output_dir(&settings), Some(dir.clone()));
        assert!(store_update_version_changed(Some("1.5.15"), "1.6.0"));
        assert!(!store_update_version_changed(Some("1.6.0"), "1.6.0"));
        assert!(!store_update_version_changed(Some(""), "1.6.0"));
        assert!(!store_update_version_changed(None, "1.6.0"));
        // A differing version is taken once, clears the record and keeps other settings.
        assert_eq!(
            take_store_update_version_at(&settings, "1.6.0").as_deref(),
            Some("1.5.15")
        );
        assert_eq!(read_store_update_version(&settings), None);
        assert_eq!(take_store_update_version_at(&settings, "1.6.0"), None);
        assert_eq!(read_default_output_dir(&settings), Some(dir.clone()));
        // A stale same-version record produces no notice and clears when no install is pending.
        write_store_update_version(&settings, Some("1.6.0")).unwrap();
        assert_eq!(take_store_update_version_at(&settings, "1.6.0"), None);
        assert_eq!(read_store_update_version(&settings), None);
        // Failed or cancelled installs clear only the record they wrote.
        write_store_update_version(&settings, Some("1.6.0")).unwrap();
        clear_store_update_version_at(&settings, "1.6.1").unwrap();
        assert_eq!(
            read_store_update_version(&settings).as_deref(),
            Some("1.6.0")
        );
        clear_store_update_version_at(&settings, "1.6.0").unwrap();
        assert_eq!(read_store_update_version(&settings), None);
        assert_eq!(take_store_update_version_at(&settings, "1.6.1"), None);
        assert_eq!(read_default_output_dir(&settings), Some(dir.clone()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_version_window_keeps_pending_update_record() {
        let dir = temp_dir("store-update-pending");
        let settings = dir.join("settings.json");
        write_store_update_version(&settings, Some("1.6.0")).unwrap();
        let install_lock = ActivityLock::try_exclusive_at(&activity_lock_path(&settings)).unwrap();
        // A second window of the pre-update version starts while the install holds the lock.
        assert_eq!(take_store_update_version_at(&settings, "1.6.0"), None);
        assert_eq!(
            read_store_update_version(&settings).as_deref(),
            Some("1.6.0")
        );
        drop(install_lock);
        // The updated version shows the notice once and clears the record.
        assert_eq!(
            take_store_update_version_at(&settings, "1.6.1").as_deref(),
            Some("1.6.0")
        );
        assert_eq!(take_store_update_version_at(&settings, "1.6.1"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_store_update_clears_while_encoder_shared_lock_held() {
        let dir = temp_dir("store-update-stale-shared");
        let settings = dir.join("settings.json");
        write_store_update_version(&settings, Some("1.6.0")).unwrap();
        let encoder_lock = ActivityLock::try_shared_at(&activity_lock_path(&settings)).unwrap();
        assert_eq!(take_store_update_version_at(&settings, "1.6.0"), None);
        assert_eq!(read_store_update_version(&settings), None);
        drop(encoder_lock);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_update_record_is_consumed_once_across_windows() {
        let dir = temp_dir("store-update-once");
        let settings = dir.join("settings.json");
        write_store_update_version(&settings, Some("1.6.0")).unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let settings = settings.clone();
                let barrier = Arc::clone(&barrier);
                thread::spawn(move || {
                    barrier.wait();
                    take_store_update_version_at(&settings, "1.6.1")
                })
            })
            .collect();
        let taken: Vec<_> = handles
            .into_iter()
            .filter_map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(taken, vec!["1.6.0".to_string()]);
        assert_eq!(read_store_update_version(&settings), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn repo_stars_are_reused_for_six_hours() {
        let dir = std::env::temp_dir().join(format!("borncompress-stars-{}", std::process::id()));
        let settings = dir.join("settings.json");
        assert_eq!(read_repo_stars(&settings, 100), (None, false));
        write_repo_stars(&settings, 33, 1_000).unwrap();
        assert_eq!(read_repo_stars(&settings, 1_000), (Some(33), true));
        let limit = 1_000 + STARS_MAX_AGE_SECONDS;
        assert_eq!(read_repo_stars(&settings, limit - 1), (Some(33), true));
        assert_eq!(read_repo_stars(&settings, limit), (Some(33), false));
        // A clock set back must not keep an old count forever.
        assert_eq!(read_repo_stars(&settings, 500), (Some(33), false));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn trim_volume_levels_and_mute() {
        let volume = TrimVolume::default().with_level(40.4);
        assert_eq!((volume.percent, volume.muted), (40, false));
        let muted = volume.toggled();
        assert!(muted.is_silent());
        assert_eq!(muted.toggled(), volume);
        assert_eq!(muted.with_level(60.0).percent, 60);
        assert!(!muted.with_level(60.0).is_silent());
        let zero = volume.with_level(-5.0);
        assert!(zero.is_silent());
        assert_eq!(zero.toggled().percent, 50);
    }
}
