#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;
mod close_guard;
mod player;
#[cfg(feature = "store")]
mod store_update;
mod trim;

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

#[cfg(not(feature = "store"))]
use borncompress_core::UPDATE_FAILED_ARG;
#[cfg(feature = "store")]
use borncompress_core::{
    ActivityLock, ActivityLockError, StoreFlowEvent, StoreFlowPhase, StoreUpdateFailure,
    StoreUpdateFinish, StoreUpdateProgress, clear_store_update_version, may_start_job, store_flow,
    take_store_update_version,
};
use borncompress_core::{
    CancelFlag, CoreError, EncodeJob, EncodeOptions, MAX_WARN_DURATION_SECONDS, RunOutcome,
    TrimRange, TrimVolume, UPDATE_REPO, UPDATED_ARG, available_cpus, copy_or_remux,
    default_output_path, detect_h264_encoder, env_flag, extract_frame, find_ffmpeg, format_count,
    format_duration, free_output_path, get_video_duration, get_video_info, load_default_output_dir,
    load_save_beside_video, load_trim_volume, may_start_update, remember_output_dir,
    remember_save_beside_video, remember_trim_volume, remove_partial_output, same_file_path,
    should_copy_source,
};
#[cfg(not(feature = "store"))]
use borncompress_core::{
    UpdateInfo, check_for_update, download_update, fetch_repo_stars, install_update,
    load_repo_stars, remember_repo_stars,
};
use windows_pickers::{OpenFilePicker, SaveFilePicker};
use windows_reactor::*;

use player::Player;
use trim::{DragTarget, Handle, MIN_TRIM_SPAN, Metrics, TrimState};

// ---------------------------------------------------------------------------
// Constants / copy
// ---------------------------------------------------------------------------

const APP_NAME: &str = "BornCompress";
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
#[cfg(feature = "store")]
const BUSY_TITLE: &str = "BornCompress is busy";
#[cfg(feature = "store")]
const BUSY_MESSAGE: &str = "Try again when the other window finishes.";
#[cfg(feature = "store")]
const LOCK_UNAVAILABLE_TITLE: &str = "Couldn't install the update";
#[cfg(feature = "store")]
const LOCK_UNAVAILABLE_MESSAGE: &str = "Couldn't access the app data folder. Try again.";
const VIDEO_EXTENSIONS: [&str; 15] = [
    "mp4", "mkv", "avi", "mov", "webm", "m4v", "wmv", "flv", "ts", "mts", "m2ts", "mpg", "mpeg",
    "3gp", "ogv",
];
const PREVIEW_FILTER: &str = "scale=960:540:force_original_aspect_ratio=decrease";
/// The form is part of the BornCode website; the app itself sends nothing.
const FEEDBACK_PAGE: &str = "borncode.app/feedback";
/// GitHub's mark on a 16 px grid.
const GITHUB_MARK: &str = "M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.012 8.012 0 0 0 16 8c0-4.42-3.58-8-8-8z";
const STAR_GLYPH: &str = "\u{E735}";
const TRIM_TICK: Duration = Duration::from_millis(33);
const FOCUS_DELAY: Duration = Duration::from_millis(100);
const VOLUME_SAVE_DELAY: Duration = Duration::from_millis(400);
/// Long enough for the confirmation dialog to finish closing.
const DIALOG_CLOSE_DELAY: Duration = Duration::from_millis(400);
/// How long the Copy button confirms the copy.
const COPIED_DELAY: Duration = Duration::from_secs(2);
/// The window has to be on screen before it can be raised.
const RAISE_DELAY: Duration = Duration::from_millis(300);

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[derive(Clone, PartialEq)]
struct Startup {
    path: Option<PathBuf>,
    update: Option<UpdateOutcome>,
}

/// How the update that reopened the app ended.
#[derive(Clone, Copy, Debug, PartialEq)]
enum UpdateOutcome {
    Installed,
    #[cfg(not(feature = "store"))]
    Failed(i32),
}

#[derive(Clone)]
struct Pending {
    job: EncodeJob,
}

enum Screen {
    Idle,
    Trim(Box<TrimState>),
    Working {
        output: PathBuf,
        percent: Option<u32>,
        cancelling: bool,
    },
    Done {
        output: PathBuf,
        size_mb: f64,
    },
}

#[derive(Clone)]
struct UpdateFailure {
    message: &'static str,
    details: String,
}

impl UpdateFailure {
    #[cfg(not(feature = "store"))]
    fn github(details: String) -> Self {
        Self {
            message: "Check your connection, or download the installer from GitHub.",
            details,
        }
    }

    #[cfg(feature = "store")]
    fn store_finish(finish: StoreUpdateFinish) -> Self {
        Self {
            message: finish
                .failure_message()
                .unwrap_or_else(|| StoreUpdateFailure::Other.message()),
            details: finish.failure_details().unwrap_or_default(),
        }
    }
}

#[cfg(feature = "store")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StoreIssue {
    Busy,
    Unavailable,
}

#[cfg(feature = "store")]
fn store_issue(error: ActivityLockError) -> StoreIssue {
    match error {
        ActivityLockError::Busy => StoreIssue::Busy,
        ActivityLockError::Unavailable => StoreIssue::Unavailable,
    }
}

#[cfg(feature = "store")]
fn store_issue_text(issue: StoreIssue) -> (&'static str, &'static str) {
    match issue {
        StoreIssue::Busy => (BUSY_TITLE, BUSY_MESSAGE),
        StoreIssue::Unavailable => (LOCK_UNAVAILABLE_TITLE, LOCK_UNAVAILABLE_MESSAGE),
    }
}

#[cfg(feature = "store")]
fn shared_encode_lock<T>(
    may_start: bool,
    try_lock: impl FnOnce() -> Result<T, ActivityLockError>,
) -> Result<Option<T>, ()> {
    if !may_start {
        return Err(());
    }
    match try_lock() {
        Ok(lock) => Ok(Some(lock)),
        Err(ActivityLockError::Busy) => Err(()),
        Err(ActivityLockError::Unavailable) => Ok(None),
    }
}

#[derive(Clone)]
enum UpdateState {
    #[cfg(not(feature = "store"))]
    Available(UpdateInfo),
    #[cfg(feature = "store")]
    StoreAvailable {
        issue: Option<StoreIssue>,
    },
    #[cfg(not(feature = "store"))]
    Downloading {
        percent: u32,
    },
    #[cfg(feature = "store")]
    StoreInstalling {
        progress: StoreUpdateProgress,
        cancelling: bool,
    },
    Failed(UpdateFailure),
}

#[derive(Clone)]
struct UiError {
    title: String,
    message: String,
    details: String,
}

impl UiError {
    fn ffmpeg_missing() -> Self {
        Self {
            title: "FFmpeg is missing".to_string(),
            message: "Reinstall BornCompress to restore it.".to_string(),
            details: String::new(),
        }
    }

    #[cfg(not(feature = "store"))]
    fn update_failed(code: i32) -> Self {
        Self {
            title: "Couldn't install the update".to_string(),
            message: "Try again, or download the installer from GitHub.".to_string(),
            details: format!("Windows Installer error {code}"),
        }
    }

    #[cfg(feature = "store")]
    fn busy() -> Self {
        Self {
            title: BUSY_TITLE.to_string(),
            message: BUSY_MESSAGE.to_string(),
            details: String::new(),
        }
    }

    fn picker(error: String) -> Self {
        Self {
            title: "Couldn't open the file picker".to_string(),
            message: "Try again.".to_string(),
            details: error,
        }
    }

    fn from_failure(kind: FailKind, details: String) -> Self {
        match kind {
            FailKind::ReadVideo => Self {
                title: "Couldn't read this video".to_string(),
                message: "Choose a different file.".to_string(),
                details,
            },
            FailKind::TooLong => Self {
                title: "Video is too long for 19 MB".to_string(),
                message: "Compress a shorter clip.".to_string(),
                details,
            },
            FailKind::SaveOutput => Self {
                title: "Couldn't save the output".to_string(),
                message: "Choose another save location.".to_string(),
                details,
            },
            FailKind::EncodeFailed => Self {
                title: "Compression failed".to_string(),
                message: "Try another video, or check Details.".to_string(),
                details,
            },
            FailKind::Internal => Self {
                title: "Couldn't start compression".to_string(),
                message: "Reinstall BornCompress if this keeps happening.".to_string(),
                details,
            },
        }
    }
}

#[derive(Clone, Copy)]
enum FailKind {
    ReadVideo,
    TooLong,
    SaveOutput,
    EncodeFailed,
    Internal,
}

#[derive(Clone)]
enum WorkerEvent {
    Progress(u32),
    Done { output: PathBuf, size_mb: f64 },
    NeedsConfirm { job: EncodeJob },
    Cancelled,
    Failed { kind: FailKind, details: String },
}

enum Message {
    ChooseVideo,
    VideoPicked(Result<Option<PathBuf>, String>),
    ChooseOutput,
    OutputPicked(Result<Option<PathBuf>, String>),
    Dropped(Option<PathBuf>),
    DragActive(bool),
    BesideVideoChanged(bool),
    Compress,
    Cancel,
    ConfirmClosed(ContentDialogResult),
    WindowReady,
    RaiseWindow,
    CloseRequested,
    CloseWindow,
    Worker(WorkerEvent),
    OpenVideo,
    ShowInFolder,
    CopyVideo,
    VideoCopied(Result<(), String>),
    CopiedShown,
    CompressAnother,
    DismissError,
    // Trim
    OpenTrim,
    TrimSurface(Metrics),
    TrimDragStart {
        target: DragTarget,
        x: f64,
        window_x: f64,
    },
    TrimDragMove(f64),
    TrimDragEnd,
    TrimNudge(Handle, f64),
    TrimPlayPause,
    TrimFocus,
    TrimMute,
    TrimVolume(f64),
    SaveVolume,
    TrimTick,
    TrimReset,
    TrimPreviewReady {
        session: u64,
        generation: u64,
        path: PathBuf,
    },
    TrimReady {
        session: u64,
        duration: f64,
        start: f64,
        end: f64,
        player: Option<Player>,
    },
    TrimFailed {
        session: u64,
        kind: FailKind,
        details: String,
    },
    TrimApply,
    TrimCancel,
    // Update
    #[cfg(not(feature = "store"))]
    UpdateFound(UpdateInfo),
    #[cfg(feature = "store")]
    StoreCheckPrepared(store_update::StoreCheck),
    #[cfg(feature = "store")]
    StoreCheckReady,
    #[cfg(feature = "store")]
    StoreCheckTimedOut,
    InstallUpdate,
    #[cfg(feature = "store")]
    StoreUpdateStarted(Result<store_update::StoreUpdateOperation, StoreUpdateFinish>),
    #[cfg(feature = "store")]
    StoreUpdateProgress(StoreUpdateProgress),
    #[cfg(feature = "store")]
    StoreUpdateCompleted,
    #[cfg(feature = "store")]
    StoreUpdateFinished(StoreUpdateFinish),
    #[cfg(feature = "store")]
    CancelStoreUpdate,
    #[cfg(feature = "store")]
    DismissStoreIssue,
    DismissUpdate,
    DismissUpdated,
    #[cfg(not(feature = "store"))]
    StarsLoaded(u64),
    OpenRepo,
    OpenFeedback,
    #[cfg(not(feature = "store"))]
    UpdateProgress(u32),
    #[cfg(not(feature = "store"))]
    UpdateDownloaded(Result<PathBuf, String>),
}

struct CompressApp {
    tools: Option<PathBuf>,
    input: Option<PathBuf>,
    input_size: Option<u64>,
    output: Option<PathBuf>,
    /// Named in the Save dialog, which asks before replacing a file.
    output_picked: bool,
    trim: Option<TrimRange>,
    trim_dir: Option<PathBuf>,
    trim_session: u64,
    default_output_dir: Option<PathBuf>,
    /// Save next to the source; the remembered folder waits until this is off.
    beside_video: bool,
    /// Set while the Copy button confirms the copy.
    copied: Option<ComponentTimer>,
    volume: TrimVolume,
    /// Set while a volume change waits to be saved.
    volume_save: Option<ComponentTimer>,
    screen: Screen,
    error: Option<UiError>,
    pending: Option<Pending>,
    /// Set while the dialog closes before the window does.
    closing: Option<ComponentTimer>,
    /// Set until a window reopened by an update has been raised.
    raise: Option<ComponentTimer>,
    cancel_flag: Option<CancelFlag>,
    worker: Option<thread::JoinHandle<()>>,
    update: Option<UpdateState>,
    #[cfg(feature = "store")]
    store_update: Option<store_update::StoreUpdate>,
    #[cfg(feature = "store")]
    store_operation: Option<store_update::StoreUpdateOperation>,
    #[cfg(feature = "store")]
    store_check: Option<store_update::StoreCheck>,
    #[cfg(feature = "store")]
    encode_lock: Option<ActivityLock>,
    #[cfg(feature = "store")]
    install_lock: Option<ActivityLock>,
    /// Reopened by a finished update.
    updated: bool,
    stars: Option<u64>,
    drag_active: bool,
}

impl Component for CompressApp {
    type Input = Startup;
    type Message = Message;

    fn create(input: &Startup, context: &ComponentContext<Self>) -> Self {
        let tools = find_ffmpeg();
        #[cfg(not(feature = "store"))]
        let (stars, stars_fresh) = load_repo_stars();
        #[cfg(feature = "store")]
        let stars: Option<u64> = None;
        #[cfg(feature = "store")]
        let updated = take_store_update_version(APP_VERSION).is_some();
        #[cfg(not(feature = "store"))]
        let updated = input.update == Some(UpdateOutcome::Installed);
        let mut app = Self {
            error: match input.update {
                _ if tools.is_none() => Some(UiError::ffmpeg_missing()),
                #[cfg(not(feature = "store"))]
                Some(UpdateOutcome::Failed(code)) => Some(UiError::update_failed(code)),
                _ => None,
            },
            tools,
            input: None,
            input_size: None,
            output: None,
            output_picked: false,
            trim: None,
            trim_dir: None,
            trim_session: 0,
            default_output_dir: load_default_output_dir(),
            beside_video: load_save_beside_video(),
            copied: None,
            volume: load_trim_volume(),
            volume_save: None,
            screen: Screen::Idle,
            pending: None,
            closing: None,
            raise: input
                .update
                .map(|_| context.set_timeout(RAISE_DELAY, Message::RaiseWindow)),
            cancel_flag: None,
            worker: None,
            update: None,
            #[cfg(feature = "store")]
            store_update: None,
            #[cfg(feature = "store")]
            store_operation: None,
            #[cfg(feature = "store")]
            store_check: None,
            #[cfg(feature = "store")]
            encode_lock: None,
            #[cfg(feature = "store")]
            install_lock: None,
            updated,
            stars,
            drag_active: false,
        };
        if let Some(path) = &input.path {
            app.set_input(path.clone());
            app.open_trim(context);
            // Opening a file from Explorer is not choosing a video; keep the update notice.
            app.updated = updated;
        }

        #[cfg(feature = "store")]
        {
            #[cfg(debug_assertions)]
            if let Some(update) = store_update::simulated() {
                app.store_update_found(update);
                return app;
            }
            let _ = context.run_window(move |window| {
                match store_update::prepare_check(window.as_raw()) {
                    Some(check) => Message::StoreCheckPrepared(check),
                    None => Message::WindowReady,
                }
            });
            app
        }
        #[cfg(not(feature = "store"))]
        {
            let completion = context.completion();
            if !stars_fresh {
                thread::spawn(move || {
                    if let Some(stars) = fetch_repo_stars() {
                        let _ = completion.complete(Message::StarsLoaded(stars));
                    }
                });
            }
            let completion = context.completion();
            let current = APP_VERSION.to_string();
            thread::spawn(move || {
                if let Some(info) = check_for_update(&current) {
                    let _ = completion.complete(Message::UpdateFound(info));
                }
            });
            app
        }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::ChooseVideo => {
                let accepted = OpenFilePicker::new()
                    .title("Choose video")
                    .filter_extensions("Video", VIDEO_EXTENSIONS)
                    .filter_all()
                    .request(context, |result| {
                        Message::VideoPicked(result.map_err(|error| error.to_string()))
                    });
                if !accepted {
                    self.error = Some(UiError::picker(
                        "The picker is busy. Try again.".to_string(),
                    ));
                }
            }
            Message::VideoPicked(Ok(Some(path))) => self.set_input(path),
            Message::VideoPicked(Ok(None)) => {}
            Message::VideoPicked(Err(error)) => self.error = Some(UiError::picker(error)),
            Message::ChooseOutput => {
                let current_name = self
                    .output
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| {
                        default_output_path(Path::new("video"), None)
                            .to_string_lossy()
                            .into_owned()
                    });
                let parent = self
                    .output
                    .as_ref()
                    .and_then(|path| path.parent())
                    .map(Path::to_path_buf);
                let mut picker = SaveFilePicker::new()
                    .title("Save output")
                    .filter_extensions("MP4 video", ["mp4"])
                    .filter_all()
                    .suggested_name(current_name)
                    .default_extension("mp4");
                if let Some(parent) = parent {
                    picker = picker.default_folder(parent);
                }
                let accepted = picker.request(context, |result| {
                    Message::OutputPicked(result.map_err(|error| error.to_string()))
                });
                if !accepted {
                    self.error = Some(UiError::picker(
                        "The picker is busy. Try again.".to_string(),
                    ));
                }
            }
            Message::OutputPicked(Ok(Some(path))) => {
                let path = normalize_output(path);
                if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
                    let _ = remember_output_dir(&path);
                    self.default_output_dir = Some(parent.to_path_buf());
                }
                self.output = Some(path);
                self.output_picked = true;
                self.error = None;
            }
            Message::OutputPicked(Ok(None)) => {}
            Message::OutputPicked(Err(error)) => self.error = Some(UiError::picker(error)),
            Message::Dropped(Some(path)) if matches!(self.screen, Screen::Idle) => {
                self.drag_active = false;
                if path.is_file() {
                    self.set_input(path);
                }
            }
            Message::Dropped(_) => self.drag_active = false,
            Message::DragActive(active) => self.drag_active = active,
            Message::BesideVideoChanged(checked) => {
                // The checkbox also reports the value set by the view.
                if checked != self.beside_video {
                    self.beside_video = checked;
                    let _ = remember_save_beside_video(checked);
                    self.output = self.input.as_deref().map(|input| self.output_for(input));
                    self.output_picked = false;
                }
            }
            Message::Compress => {
                if matches!(self.screen, Screen::Idle) {
                    self.begin_job(context.completion());
                }
            }
            Message::Cancel => {
                if let Screen::Working { cancelling, .. } = &mut self.screen
                    && !*cancelling
                {
                    *cancelling = true;
                    if let Some(flag) = &self.cancel_flag {
                        flag.cancel();
                    }
                }
            }
            Message::WindowReady => {}
            Message::RaiseWindow => {
                self.raise = None;
                let _ = context.run_window(|window| {
                    raise_window(window.as_raw());
                    Message::WindowReady
                });
            }
            Message::CloseRequested => {
                self.pending = None;
                self.closing = Some(context.set_timeout(DIALOG_CLOSE_DELAY, Message::CloseWindow));
            }
            Message::CloseWindow => {
                let _ = context.close_window();
            }
            Message::ConfirmClosed(result) => {
                close_guard::disarm();
                if !matches!(result, ContentDialogResult::Primary) {
                    self.pending = None;
                    return;
                }
                let Some(mut pending) = self.pending.take() else {
                    return;
                };
                #[cfg(feature = "store")]
                {
                    match shared_encode_lock(
                        may_start_job(self.store_update_busy()),
                        ActivityLock::try_shared,
                    ) {
                        Ok(lock) => self.encode_lock = lock,
                        Err(()) => {
                            self.error = Some(UiError::busy());
                            return;
                        }
                    }
                }
                self.refresh_output();
                if let Some(output) = &self.output {
                    pending.job.output = output.clone();
                }
                let cancel = CancelFlag::new();
                self.cancel_flag = Some(cancel.clone());
                self.error = None;
                self.screen = Screen::Working {
                    output: pending.job.output.clone(),
                    percent: None,
                    cancelling: false,
                };
                let completion = context.completion();
                self.worker = Some(thread::spawn(move || {
                    run_encoding_worker(pending.job, cancel, completion);
                }));
            }
            Message::Worker(event) => {
                self.on_worker_event(event);
                if self.pending.is_some() {
                    self.rearm_confirm_close_guard(context);
                }
            }
            Message::OpenVideo => {
                if let Screen::Done { output, .. } = &self.screen
                    && let Err(error) = open_with_shell(output)
                {
                    self.error = Some(UiError {
                        title: "Couldn't open the video".to_string(),
                        message: "Use Show in folder instead.".to_string(),
                        details: error,
                    });
                }
            }
            Message::ShowInFolder => {
                if let Screen::Done { output, .. } = &self.screen
                    && let Err(error) = show_in_folder(output)
                {
                    self.error = Some(UiError {
                        title: "Couldn't open the folder".to_string(),
                        message: "Open Explorer and find the file there.".to_string(),
                        details: error,
                    });
                }
            }
            Message::CopyVideo => {
                if let Screen::Done { output, .. } = &self.screen {
                    let output = output.clone();
                    let _ = context.run_window(move |window| {
                        Message::VideoCopied(clipboard::copy_file(window.as_raw(), &output))
                    });
                }
            }
            Message::VideoCopied(Ok(())) => {
                self.error = None;
                self.copied = Some(context.set_timeout(COPIED_DELAY, Message::CopiedShown));
            }
            Message::VideoCopied(Err(error)) => {
                self.copied = None;
                self.error = Some(UiError {
                    title: "Couldn't copy the video".to_string(),
                    message: "Use Show in folder instead.".to_string(),
                    details: error,
                });
            }
            Message::CopiedShown => self.copied = None,
            Message::CompressAnother => {
                self.copied = None;
                self.input = None;
                self.input_size = None;
                self.output = None;
                self.trim = None;
                self.error = None;
                self.pending = None;
                self.cancel_flag = None;
                self.drag_active = false;
                self.screen = Screen::Idle;
            }
            Message::DismissError => self.error = None,

            // ---- Trim -------------------------------------------------------
            Message::OpenTrim => self.open_trim(context),
            Message::TrimSurface(metrics) => {
                if let Screen::Trim(state) = &mut self.screen {
                    state.set_metrics(metrics);
                }
            }
            Message::TrimDragStart {
                target,
                x,
                window_x,
            } => self.edit_trim(context, |state| state.begin_drag(target, x, window_x)),
            Message::TrimDragMove(window_x) => {
                let dragged = match &mut self.screen {
                    Screen::Trim(state) => state.drag_to(window_x),
                    _ => false,
                };
                if dragged {
                    self.refresh_frame(context);
                }
            }
            Message::TrimDragEnd => {
                let returned = match &mut self.screen {
                    Screen::Trim(state) => state.end_drag(),
                    _ => false,
                };
                if returned {
                    self.refresh_frame(context);
                }
            }
            Message::TrimNudge(handle, delta) => {
                self.edit_trim(context, |state| state.nudge(handle, delta));
            }
            Message::TrimReset => self.edit_trim(context, TrimState::reset),
            Message::TrimFocus => {
                if let Screen::Trim(state) = &self.screen {
                    state.take_focus();
                }
            }
            Message::TrimPlayPause => {
                if let Screen::Trim(state) = &mut self.screen {
                    state.toggle_play();
                    state.timer = state
                        .playing
                        .then(|| context.set_timeout(TRIM_TICK, Message::TrimTick));
                }
            }
            Message::TrimTick => {
                if let Screen::Trim(state) = &mut self.screen {
                    state.tick();
                    state.timer = state
                        .playing
                        .then(|| context.set_timeout(TRIM_TICK, Message::TrimTick));
                }
            }
            Message::TrimMute => self.set_volume(self.volume.toggled(), context),
            Message::TrimVolume(percent) => {
                // The slider also reports values set by the view; those must not unmute.
                if self.volume.with_level(percent).percent != self.volume.percent {
                    self.set_volume(self.volume.with_level(percent), context);
                }
            }
            Message::SaveVolume => self.save_volume(),
            Message::TrimPreviewReady {
                session,
                generation,
                path,
            } => {
                if let Screen::Trim(state) = &mut self.screen
                    && state.session == session
                    && state.frame_generation.load(Ordering::SeqCst) == generation
                {
                    state.frame = Some(path);
                }
            }
            Message::TrimReady {
                session,
                duration,
                start,
                end,
                player,
            } => {
                let mut ready = false;
                if let Screen::Trim(state) = &mut self.screen
                    && state.session == session
                    && state.preparing
                {
                    state.preparing = false;
                    state.duration = duration;
                    state.start = start;
                    state.end = end;
                    state.playhead = start;
                    state.set_player(player);
                    // The Play button can take the focus once this change has enabled it.
                    state.timer = Some(context.set_timeout(FOCUS_DELAY, Message::TrimFocus));
                    ready = true;
                }
                if ready {
                    self.refresh_frame(context);
                }
            }
            Message::TrimFailed {
                session,
                kind,
                details,
            } => {
                let matches_session =
                    matches!(&self.screen, Screen::Trim(state) if state.session == session);
                if matches_session {
                    self.screen = Screen::Idle;
                    self.error = Some(UiError::from_failure(kind, details));
                    self.cleanup_trim_dir();
                }
            }
            Message::TrimApply => {
                let apply = match &self.screen {
                    Screen::Trim(state) if !state.preparing => Some(state.range()),
                    _ => None,
                };
                if let Some(trim) = apply {
                    self.trim = trim;
                    self.screen = Screen::Idle;
                    self.error = None;
                    self.cleanup_trim_dir();
                }
            }
            Message::TrimCancel => {
                if matches!(self.screen, Screen::Trim(_)) {
                    self.screen = Screen::Idle;
                    self.cleanup_trim_dir();
                }
            }

            // ---- Update -----------------------------------------------------
            #[cfg(not(feature = "store"))]
            Message::UpdateFound(info) => {
                if self.update.is_none() {
                    self.update = Some(UpdateState::Available(info));
                }
            }
            #[cfg(feature = "store")]
            Message::StoreCheckPrepared(mut check) => {
                if self.store_check.is_some() || self.update.is_some() {
                    return;
                }
                let Some(receiver) = check.take_receiver() else {
                    return;
                };
                self.store_check = Some(check);
                let completion = context.completion();
                thread::spawn(move || {
                    let message = match receiver.recv_timeout(store_update::CHECK_TIMEOUT) {
                        Ok(()) => Message::StoreCheckReady,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            Message::StoreCheckTimedOut
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                    };
                    let _ = completion.complete(message);
                });
            }
            #[cfg(feature = "store")]
            Message::StoreCheckReady => {
                let Some(check) = self.store_check.take() else {
                    return;
                };
                if self.update.is_some() {
                    return;
                }
                if let Some(update) = check.finish() {
                    self.store_update_found(update);
                }
            }
            #[cfg(feature = "store")]
            Message::StoreCheckTimedOut => {
                let Some(check) = self.store_check.take() else {
                    return;
                };
                check.timeout();
            }
            #[cfg(feature = "store")]
            Message::StoreUpdateStarted(result) => {
                let phase = self.store_phase();
                match result {
                    Ok(operation) => {
                        if phase != StoreFlowPhase::Installing {
                            let _ = operation.cancel();
                            return;
                        }
                        if self.store_cancelling() && operation.cancel().is_err() {
                            self.set_store_cancelling(false);
                        }
                        let terminal = operation.terminal_finish();
                        self.store_operation = Some(operation);
                        if let Some(finish) = terminal {
                            self.on_store_finished(finish, context);
                        }
                    }
                    Err(finish) => {
                        let outcome = store_flow(phase, StoreFlowEvent::Failed, self.working());
                        if outcome.accepted {
                            self.store_fail(finish);
                        }
                    }
                }
            }
            #[cfg(feature = "store")]
            Message::StoreUpdateProgress(progress) => {
                let outcome =
                    store_flow(self.store_phase(), StoreFlowEvent::Progress, self.working());
                if !outcome.accepted {
                    return;
                }
                if let Some(UpdateState::StoreInstalling {
                    progress: current, ..
                }) = &mut self.update
                {
                    *current = progress;
                }
            }
            #[cfg(feature = "store")]
            Message::StoreUpdateCompleted => {
                if self.store_phase() != StoreFlowPhase::Installing {
                    return;
                }
                let Some(operation) = self.store_operation.as_ref() else {
                    return;
                };
                let Some(finish) = operation.terminal_finish() else {
                    return;
                };
                self.on_store_finished(finish, context);
            }
            #[cfg(feature = "store")]
            Message::StoreUpdateFinished(finish) => self.on_store_finished(finish, context),
            #[cfg(feature = "store")]
            Message::CancelStoreUpdate => {
                let outcome = store_flow(
                    self.store_phase(),
                    StoreFlowEvent::CancelRequested,
                    self.working(),
                );
                if !outcome.accepted {
                    return;
                }
                if let Some(UpdateState::StoreInstalling { cancelling, .. }) = &mut self.update {
                    if *cancelling {
                        return;
                    }
                    *cancelling = true;
                }
                if let Some(operation) = &self.store_operation
                    && operation.cancel().is_err()
                {
                    self.set_store_cancelling(false);
                }
            }
            #[cfg(feature = "store")]
            Message::DismissStoreIssue => {
                if let Some(UpdateState::StoreAvailable { issue }) = &mut self.update {
                    *issue = None;
                }
            }
            Message::DismissUpdate => {
                #[cfg(feature = "store")]
                {
                    let outcome = store_flow(
                        self.store_phase(),
                        StoreFlowEvent::Dismissed,
                        self.working(),
                    );
                    if !outcome.accepted {
                        return;
                    }
                    self.update = None;
                    self.store_update = None;
                }
                #[cfg(not(feature = "store"))]
                {
                    self.update = None;
                }
            }
            Message::DismissUpdated => self.updated = false,
            #[cfg(not(feature = "store"))]
            Message::StarsLoaded(stars) => {
                self.stars = Some(stars);
                let _ = remember_repo_stars(stars);
            }
            Message::OpenRepo => {
                let url = format!("https://github.com/{UPDATE_REPO}");
                if let Err(error) = open_with_shell(Path::new(&url)) {
                    self.error = Some(UiError {
                        title: "Couldn't open GitHub".to_string(),
                        message: format!("Go to github.com/{UPDATE_REPO}."),
                        details: error,
                    });
                }
            }
            Message::OpenFeedback => {
                let url = format!("https://{FEEDBACK_PAGE}?app=borncompress&v={APP_VERSION}");
                if let Err(error) = open_with_shell(Path::new(&url)) {
                    self.error = Some(UiError {
                        title: "Couldn't open the feedback page".to_string(),
                        message: format!("Go to {FEEDBACK_PAGE}."),
                        details: error,
                    });
                }
            }
            Message::InstallUpdate => {
                if !may_start_update(matches!(self.screen, Screen::Working { .. })) {
                    return;
                }
                #[cfg(not(feature = "store"))]
                if let Some(UpdateState::Available(info)) = &self.update {
                    let info = info.clone();
                    self.error = None;
                    self.updated = false;
                    self.update = Some(UpdateState::Downloading { percent: 0 });
                    let completion = context.completion();
                    thread::spawn(move || {
                        let dest = update_dest_path();
                        let progress_completion = completion.clone();
                        let result = download_update(&info, &dest, |percent| {
                            let _ = progress_completion
                                .clone()
                                .complete(Message::UpdateProgress(percent));
                        });
                        let _ =
                            completion.complete(Message::UpdateDownloaded(result.map(|()| dest)));
                    });
                }
                #[cfg(feature = "store")]
                if matches!(self.update, Some(UpdateState::StoreAvailable { .. })) {
                    let outcome = store_flow(
                        self.store_phase(),
                        StoreFlowEvent::InstallRequested,
                        self.working(),
                    );
                    if !outcome.accepted {
                        return;
                    }
                    let Some(pending) = self.store_update.clone() else {
                        return;
                    };
                    let lock = match ActivityLock::try_exclusive() {
                        Ok(lock) => lock,
                        Err(error) => {
                            if let Some(UpdateState::StoreAvailable { issue }) = &mut self.update {
                                *issue = Some(store_issue(error));
                            }
                            return;
                        }
                    };
                    self.install_lock = Some(lock);
                    self.error = None;
                    self.updated = false;
                    self.store_operation = None;
                    self.update = Some(UpdateState::StoreInstalling {
                        progress: StoreUpdateProgress {
                            percent: 0,
                            installing: false,
                        },
                        cancelling: false,
                    });
                    let completion = context.completion();
                    let queued = context.run_window(move |window| {
                        let result = store_update::start(window.as_raw(), pending, completion);
                        Message::StoreUpdateStarted(result)
                    });
                    if !queued {
                        let outcome =
                            store_flow(self.store_phase(), StoreFlowEvent::Failed, self.working());
                        if outcome.accepted {
                            self.store_fail(StoreUpdateFinish::failed_other(None));
                        }
                    }
                }
            }
            #[cfg(not(feature = "store"))]
            Message::UpdateProgress(percent) => {
                if let Some(UpdateState::Downloading { percent: current }) = &mut self.update {
                    *current = percent;
                }
            }
            #[cfg(not(feature = "store"))]
            Message::UpdateDownloaded(result) => match result {
                Ok(path) => match launch_installer(&path) {
                    Ok(()) => {
                        self.update = None;
                        let _ = context.close_window();
                    }
                    Err(error) => {
                        self.update = Some(UpdateState::Failed(UpdateFailure::github(error)))
                    }
                },
                Err(error) => self.update = Some(UpdateState::Failed(UpdateFailure::github(error))),
            },
        }
    }

    fn view(&self, _input: &Startup, context: &mut ViewContext<Self>) -> View {
        let theme = match env_flag("BORNCOMPRESS_THEME", "BORNCODE_THEME").as_deref() {
            Some("light") => WindowTheme::Light,
            Some("dark") => WindowTheme::Dark,
            _ => WindowTheme::System,
        };
        let (width, height) = self.window_size();
        let mut visuals = WindowVisuals::new()
            .client_size(width, height)
            .theme(theme)
            .backdrop(SystemBackdrop::Mica)
            .constraints(WindowConstraints {
                min_width: Some(if matches!(self.screen, Screen::Trim(_)) {
                    520.0
                } else {
                    436.0
                }),
                min_height: Some(if matches!(self.screen, Screen::Trim(_)) {
                    420.0
                } else {
                    300.0
                }),
                max_width: None,
                max_height: None,
            });
        let mut title_bar = TitleBar::new().title(APP_NAME);
        if let Some(icon) = asset_path("borncompress.ico") {
            if let Ok(image) = Icon::image_file(&icon) {
                title_bar = title_bar.icon(image);
            }
            visuals = visuals.icon(icon.to_string_lossy().into_owned());
        }
        context.window_visuals(visuals);
        context.window_title(APP_NAME);
        if matches!(self.screen, Screen::Trim(_)) {
            // Moving the window by its title bar takes the focus off the screen as well.
            context.on_window_placement(context.callback(|_: WindowPlacement| Message::TrimFocus));
        }

        let content: View = match &self.screen {
            Screen::Idle => self.idle_view(context),
            Screen::Trim(state) => state.view(context),
            Screen::Working {
                output,
                percent,
                cancelling,
            } => self.working_view(output, *percent, *cancelling, context),
            Screen::Done { output, size_mb } => self.done_view(output, *size_mb, context),
        };
        let is_trim = matches!(self.screen, Screen::Trim(_));
        let body: View = if is_trim {
            // The banner comes last, so the video panel keeps its place in the tree and its swap
            // chain. The video gives up the height: the window and the track below don't move.
            let mut layers: Vec<View> = vec![Border::new().grid_row(1).content(content).into()];
            let mut top: Vec<View> = Vec::new();
            if let Some(notice) = self.updated_notice(context) {
                top.push(notice);
            }
            if let Some(banner) = self.update_banner(context) {
                top.push(banner);
            }
            if !top.is_empty() {
                layers.push(
                    Border::new()
                        .margin(Thickness::new(0.0, 0.0, 0.0, 16.0))
                        .content(StackPanel::new().spacing(8.0).children(top))
                        .into(),
                );
            }
            Grid::new()
                .rows([GridLength::Auto, GridLength::STAR])
                .children(layers)
                .into()
        } else {
            ScrollViewer::new()
                .horizontal_scroll_bar_visibility(ScrollBarVisibility::Disabled)
                .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
                .content(content)
                .into()
        };

        let mut root = Border::new()
            .padding(Thickness::new(
                24.0,
                20.0,
                24.0,
                if is_trim { 20.0 } else { 12.0 },
            ))
            .drop_policy(DragDropPolicy::new().storage_items(
                DragDropAction::new(DragDropOperation::Copy).caption("Compress video"),
            ))
            .on_drop(context.callback(dropped_path))
            .on_drag_enter(context.callback(drag_active))
            .on_drag_over(context.callback(drag_active))
            .on_drag_leave(context.callback(|()| Message::DragActive(false)))
            .content(body);
        if let Screen::Trim(state) = &self.screen {
            // Buttons keep their clicks to themselves, so these come from everything else.
            root = root
                .background(Color::transparent())
                .on_preview_key_down(state.space_key())
                .on_pointer_released(context.callback(|_: PointerEventInfo| Message::TrimFocus));
        }
        if self.drag_active && matches!(self.screen, Screen::Idle) {
            root = root.background(ThemeBrush::CardBackground);
        }

        let mut rows: Vec<View> = vec![
            title_bar.into(),
            Border::new().grid_row(1).content(root).into(),
        ];
        if !is_trim {
            rows.push(self.footer(context));
        }
        let view: View = Grid::new()
            .rows([GridLength::Auto, GridLength::STAR, GridLength::Auto])
            .children(rows)
            .into();
        if let Some(pending) = &self.pending {
            let body = TextBlock::new()
                .text("Output may look softer.")
                .text_wrapping(TextWrapping::Wrap);
            let dialog = ContentDialog::new()
                .is_open(true)
                .title(format!(
                    "Compress a {} video?",
                    format_duration(pending.job.duration)
                ))
                .content(body)
                .primary_button_text("Compress")
                .close_button_text("Cancel")
                .default_button(ContentDialogButton::Close)
                .on_closed(context.callback(Message::ConfirmClosed));
            view.content_dialog(dialog)
        } else {
            view
        }
    }
}

impl Drop for CompressApp {
    fn drop(&mut self) {
        self.save_volume();
        if let Some(flag) = &self.cancel_flag {
            flag.cancel();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        if let Some(dir) = &self.trim_dir {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

impl CompressApp {
    fn window_size(&self) -> (f64, f64) {
        let is_trim = matches!(self.screen, Screen::Trim(_));
        let width = if is_trim { 800.0 } else { 460.0 };
        let base = if is_trim { 640.0 } else { 412.0 };
        let main_screen =
            matches!(self.screen, Screen::Idle) || matches!(self.screen, Screen::Done { .. });
        let error_extra = match &self.error {
            Some(error) if main_screen && error.details.is_empty() => 96.0,
            Some(_) if main_screen => 148.0,
            _ => 0.0,
        };
        #[cfg(feature = "store")]
        let banner_screen = main_screen || matches!(self.screen, Screen::Working { .. });
        #[cfg(not(feature = "store"))]
        let banner_screen = main_screen;
        let update_extra = if self.update.is_some() && banner_screen {
            match &self.update {
                #[cfg(not(feature = "store"))]
                Some(UpdateState::Downloading { .. }) => 108.0,
                #[cfg(feature = "store")]
                Some(UpdateState::StoreAvailable { issue: Some(_) }) => 184.0,
                #[cfg(feature = "store")]
                Some(UpdateState::StoreInstalling { .. }) => 108.0,
                _ => 88.0,
            }
        } else {
            0.0
        };
        let updated_extra = if self.updated && matches!(self.screen, Screen::Idle) {
            66.0
        } else {
            0.0
        };
        // The trim row gains a second line once a range is set.
        let trim_extra = if self.trim.is_some() && matches!(self.screen, Screen::Idle) {
            20.0
        } else {
            0.0
        };
        (
            width,
            base + error_extra + update_extra + updated_extra + trim_extra,
        )
    }

    fn output_for(&self, input: &Path) -> PathBuf {
        let remembered = self.default_output_dir.as_deref();
        free_output_path(&default_output_path(
            input,
            remembered.filter(|_| !self.beside_video),
        ))
    }

    /// Another window may have used the automatic name since it was chosen.
    fn refresh_output(&mut self) {
        if !self.output_picked {
            self.output = self.input.as_deref().map(|input| self.output_for(input));
        }
    }

    fn set_input(&mut self, path: PathBuf) {
        self.input_size = fs::metadata(&path).ok().map(|meta| meta.len());
        self.output = Some(self.output_for(&path));
        self.output_picked = false;
        self.input = Some(path);
        self.trim = None;
        self.error = None;
        self.updated = false;
        self.pending = None;
        self.screen = Screen::Idle;
    }

    fn begin_job(&mut self, completion: ComponentCompletion<Message>) {
        let Some(input) = self.input.clone() else {
            return;
        };
        self.refresh_output();
        let Some(output) = self.output.clone() else {
            return;
        };
        let Some(ffmpeg) = self.tools.clone() else {
            self.error = Some(UiError::ffmpeg_missing());
            return;
        };
        #[cfg(feature = "store")]
        {
            match shared_encode_lock(
                may_start_job(self.store_update_busy()),
                ActivityLock::try_shared,
            ) {
                Ok(lock) => self.encode_lock = lock,
                Err(()) => {
                    self.error = Some(UiError::busy());
                    return;
                }
            }
        }
        let cancel = CancelFlag::new();
        let trim = self.trim;
        self.cancel_flag = Some(cancel.clone());
        self.error = None;
        self.pending = None;
        self.screen = Screen::Working {
            output: output.clone(),
            percent: None,
            cancelling: false,
        };
        self.worker = Some(thread::spawn(move || {
            worker_job(ffmpeg, input, output, trim, cancel, completion);
        }));
    }

    fn on_worker_event(&mut self, event: WorkerEvent) {
        match event {
            WorkerEvent::Progress(percent) => {
                if let Screen::Working {
                    percent: current, ..
                } = &mut self.screen
                {
                    *current = Some(percent);
                }
            }
            WorkerEvent::NeedsConfirm { job } => {
                if matches!(self.screen, Screen::Working { .. }) {
                    #[cfg(feature = "store")]
                    {
                        self.encode_lock = None;
                    }
                    self.pending = Some(Pending { job });
                    self.cancel_flag = None;
                    self.screen = Screen::Idle;
                }
            }
            WorkerEvent::Done { output, size_mb } => {
                #[cfg(feature = "store")]
                {
                    self.encode_lock = None;
                }
                self.cancel_flag = None;
                self.pending = None;
                self.error = None;
                self.screen = Screen::Done { output, size_mb };
            }
            WorkerEvent::Cancelled => {
                #[cfg(feature = "store")]
                {
                    self.encode_lock = None;
                }
                self.cancel_flag = None;
                self.screen = Screen::Idle;
            }
            WorkerEvent::Failed { kind, details } => {
                #[cfg(feature = "store")]
                {
                    self.encode_lock = None;
                }
                self.cancel_flag = None;
                self.screen = Screen::Idle;
                self.error = Some(UiError::from_failure(kind, details));
            }
        }
    }

    #[cfg(feature = "store")]
    fn working(&self) -> bool {
        matches!(self.screen, Screen::Working { .. })
    }

    #[cfg(feature = "store")]
    fn store_update_busy(&self) -> bool {
        matches!(self.update, Some(UpdateState::StoreInstalling { .. }))
    }

    #[cfg(feature = "store")]
    fn store_phase(&self) -> StoreFlowPhase {
        match self.update.as_ref() {
            Some(UpdateState::StoreAvailable { .. }) => StoreFlowPhase::Available,
            Some(UpdateState::StoreInstalling { .. }) => StoreFlowPhase::Installing,
            Some(UpdateState::Failed(_)) => StoreFlowPhase::Failed,
            None => StoreFlowPhase::None,
        }
    }

    #[cfg(feature = "store")]
    fn store_cancelling(&self) -> bool {
        matches!(
            self.update,
            Some(UpdateState::StoreInstalling {
                cancelling: true,
                ..
            })
        )
    }

    #[cfg(feature = "store")]
    fn set_store_cancelling(&mut self, value: bool) {
        if let Some(UpdateState::StoreInstalling { cancelling, .. }) = &mut self.update {
            *cancelling = value;
        }
    }

    fn rearm_confirm_close_guard(&self, context: &ComponentContext<Self>) {
        let completion = context.completion();
        let _ = context.run_window(move |window| {
            close_guard::arm(window.as_raw(), completion);
            Message::WindowReady
        });
    }

    #[cfg(feature = "store")]
    fn store_update_found(&mut self, update: store_update::StoreUpdate) {
        let outcome = store_flow(self.store_phase(), StoreFlowEvent::Found, self.working());
        if outcome.accepted {
            self.store_update = Some(update);
            self.update = Some(UpdateState::StoreAvailable { issue: None });
        }
    }

    #[cfg(feature = "store")]
    fn store_fail(&mut self, finish: StoreUpdateFinish) {
        self.store_update = None;
        self.store_operation = None;
        store_update::unregister_restart();
        let _ = clear_store_update_version(APP_VERSION);
        self.install_lock = None;
        self.update = Some(UpdateState::Failed(UpdateFailure::store_finish(finish)));
    }

    #[cfg(feature = "store")]
    fn on_store_finished(&mut self, finish: StoreUpdateFinish, context: &ComponentContext<Self>) {
        match finish {
            StoreUpdateFinish::Installed => {
                let outcome = store_flow(
                    self.store_phase(),
                    StoreFlowEvent::Installed,
                    self.working(),
                );
                if !outcome.accepted {
                    return;
                }
                self.store_operation = None;
                self.store_update = None;
                // Keep the exclusive lock until this window closes so another old-version window
                // cannot treat the pending-consume record as stale; the updated version consumes it.
                self.update = None;
                if outcome.close_window {
                    let _ = context.close_window();
                }
            }
            StoreUpdateFinish::Canceled => {
                let working = self.working();
                let outcome = store_flow(self.store_phase(), StoreFlowEvent::Canceled, working);
                if !outcome.accepted {
                    return;
                }
                self.store_operation = None;
                store_update::unregister_restart();
                let _ = clear_store_update_version(APP_VERSION);
                self.install_lock = None;
                self.update = Some(UpdateState::StoreAvailable { issue: None });
            }
            finish @ StoreUpdateFinish::Failed { .. } => {
                let outcome =
                    store_flow(self.store_phase(), StoreFlowEvent::Failed, self.working());
                if !outcome.accepted {
                    return;
                }
                self.store_fail(finish);
            }
        }
    }

    fn set_volume(&mut self, volume: TrimVolume, context: &ComponentContext<Self>) {
        self.volume = volume;
        if let Screen::Trim(state) = &mut self.screen {
            state.set_volume(volume);
        }
        self.volume_save = Some(context.set_timeout(VOLUME_SAVE_DELAY, Message::SaveVolume));
    }

    fn save_volume(&mut self) {
        if self.volume_save.take().is_some() {
            let _ = remember_trim_volume(self.volume);
        }
    }

    fn cleanup_trim_dir(&mut self) {
        if let Some(dir) = self.trim_dir.take() {
            let _ = fs::remove_dir_all(dir);
        }
    }

    fn open_trim(&mut self, context: &ComponentContext<Self>) {
        let Some(input) = self.input.clone() else {
            return;
        };
        let Some(ffmpeg) = self.tools.clone() else {
            self.error = Some(UiError::ffmpeg_missing());
            return;
        };
        self.cleanup_trim_dir();
        self.trim_session = self.trim_session.wrapping_add(1);
        let session = self.trim_session;
        let dir = std::env::temp_dir().join(format!(
            "borncompress-trim-{}-{session}",
            std::process::id()
        ));
        let _ = fs::create_dir_all(&dir);
        self.trim_dir = Some(dir.clone());
        self.error = None;
        self.screen = Screen::Trim(Box::new(TrimState::new(session, self.volume, context)));
        let existing = self.trim;
        let completion = context.completion();
        thread::spawn(move || {
            trim_prepare_worker(session, ffmpeg, input, existing, completion);
        });
    }

    fn edit_trim(&mut self, context: &ComponentContext<Self>, edit: impl FnOnce(&mut TrimState)) {
        if let Screen::Trim(state) = &mut self.screen
            && !state.preparing
        {
            edit(state);
            self.refresh_frame(context);
        }
    }

    /// Renders a still frame with FFmpeg for videos Windows can't play.
    fn refresh_frame(&mut self, context: &ComponentContext<Self>) {
        let time = match &self.screen {
            Screen::Trim(state) if state.player.is_none() => state.frame_time(),
            _ => return,
        };
        let Some(ffmpeg) = self.tools.clone() else {
            return;
        };
        let Some(input) = self.input.clone() else {
            return;
        };
        let Some(dir) = self.trim_dir.clone() else {
            return;
        };
        let Screen::Trim(state) = &self.screen else {
            return;
        };
        let generation = state
            .frame_generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        let flag = Arc::clone(&state.frame_generation);
        let session = state.session;
        let completion = context.completion();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(160));
            if flag.load(Ordering::SeqCst) != generation {
                return;
            }
            let path = dir.join(format!("preview-{generation}.jpg"));
            if extract_frame(&ffmpeg, &input, time, &path, PREVIEW_FILTER).is_ok() {
                let _ = completion.complete(Message::TrimPreviewReady {
                    session,
                    generation,
                    path,
                });
            }
        });
    }

    /// Version and feedback on the left, the GitHub repository with its star count on the right.
    fn footer(&self, context: &mut ViewContext<Self>) -> View {
        let version = TextBlock::new()
            .text(format!("v{APP_VERSION}"))
            .font_size(12.0)
            .opacity(0.6)
            .vertical_alignment(VerticalAlignment::Center);
        let round =
            || ResourceOverrides::new().set("ControlCornerRadius", CornerRadius::uniform(14.0));
        let feedback = Button::new()
            .content(
                TextBlock::new()
                    .text("Feedback")
                    .font_size(12.0)
                    .opacity(0.72),
            )
            .resource_overrides(round())
            .padding(Thickness::xy(10.0, 5.0))
            .grid_column(1)
            .on_click(context.callback(|()| Message::OpenFeedback));
        let mut parts: Vec<View> = vec![
            PathIcon::new().data(GITHUB_MARK).opacity(0.72).into(),
            TextBlock::new()
                .text(UPDATE_REPO)
                .font_size(12.0)
                .opacity(0.72)
                .vertical_alignment(VerticalAlignment::Center)
                .into(),
        ];
        let mut name = format!("{UPDATE_REPO} on GitHub");
        if let Some(stars) = self.stars {
            let count = format_count(stars);
            name = format!(
                "{name}, {count} {}",
                if stars == 1 { "star" } else { "stars" }
            );
            parts.push(
                FontIcon::new()
                    .glyph(STAR_GLYPH)
                    .font_size(12.0)
                    .foreground(Color::rgb(0xF5, 0xA6, 0x0B))
                    .into(),
            );
            parts.push(
                TextBlock::new()
                    .text(count)
                    .font_size(12.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .vertical_alignment(VerticalAlignment::Center)
                    .into(),
            );
        }
        let repo = Button::new()
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(6.0)
                    .children(parts),
            )
            .resource_overrides(round())
            .padding(Thickness::xy(10.0, 5.0))
            .automation_name(name)
            .horizontal_alignment(HorizontalAlignment::Right)
            .grid_column(2)
            .on_click(context.callback(|()| Message::OpenRepo));
        Grid::new()
            .columns([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .column_spacing(12.0)
            .margin(Thickness::new(24.0, 0.0, 24.0, 12.0))
            .grid_row(2)
            .children((version, feedback, repo))
            .into()
    }

    fn update_banner(&self, context: &mut ViewContext<Self>) -> Option<View> {
        match self.update.as_ref()? {
            #[cfg(not(feature = "store"))]
            UpdateState::Available(info) => Some(update_available_banner(
                format!("Version {} is available", info.version),
                true,
                context,
            )),
            #[cfg(feature = "store")]
            UpdateState::StoreAvailable { issue } => {
                let banner = update_available_banner(
                    "Update available".to_string(),
                    !self.working(),
                    context,
                );
                let Some(issue) = *issue else {
                    return Some(banner);
                };
                let (title, message) = store_issue_text(issue);
                let error: View = InfoBar::new()
                    .is_open(true)
                    .severity(InfoBarSeverity::Error)
                    .title(title)
                    .message(message)
                    .is_closable(true)
                    .on_closed(context.callback(|()| Message::DismissStoreIssue))
                    .into();
                Some(
                    StackPanel::new()
                        .spacing(8.0)
                        .children((banner, error))
                        .into(),
                )
            }
            #[cfg(not(feature = "store"))]
            UpdateState::Downloading { percent } => {
                let label = TextBlock::new()
                    .text(format!("Downloading update… {percent}%"))
                    .font_size(14.0);
                let bar = ProgressBar::new()
                    .minimum(0.0)
                    .maximum(100.0)
                    .value(f64::from(*percent));
                Some(StackPanel::new().spacing(6.0).children((label, bar)).into())
            }
            #[cfg(feature = "store")]
            UpdateState::StoreInstalling {
                progress,
                cancelling,
            } => {
                let text = if progress.installing {
                    format!("Installing update… {}%", progress.percent)
                } else {
                    format!("Downloading update… {}%", progress.percent)
                };
                let label = TextBlock::new()
                    .text(text)
                    .font_size(14.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(0);
                let cancel = Button::new()
                    .content(if *cancelling {
                        "Cancelling…"
                    } else {
                        "Cancel"
                    })
                    .is_enabled(!*cancelling)
                    .grid_column(1)
                    .on_click(context.callback(|()| Message::CancelStoreUpdate));
                let header = Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .column_spacing(8.0)
                    .children((label, cancel));
                let bar = ProgressBar::new()
                    .minimum(0.0)
                    .maximum(100.0)
                    .value(f64::from(progress.percent));
                Some(
                    StackPanel::new()
                        .spacing(6.0)
                        .children((header, bar))
                        .into(),
                )
            }
            UpdateState::Failed(failure) => {
                let bar = InfoBar::new()
                    .is_open(true)
                    .severity(InfoBarSeverity::Error)
                    .title("Couldn't install the update")
                    .message(failure.message)
                    .is_closable(true)
                    .on_closed(context.callback(|()| Message::DismissUpdate));
                if failure.details.is_empty() {
                    Some(bar.into())
                } else {
                    let details = Expander::new()
                        .header("Details")
                        .is_expanded(false)
                        .content(
                            TextBlock::new()
                                .text(failure.details.clone())
                                .font_size(12.0)
                                .opacity(0.78)
                                .text_wrapping(TextWrapping::Wrap)
                                .is_text_selection_enabled(true),
                        );
                    Some(
                        StackPanel::new()
                            .spacing(8.0)
                            .children((bar, details))
                            .into(),
                    )
                }
            }
        }
    }

    fn updated_notice(&self, context: &mut ViewContext<Self>) -> Option<View> {
        self.updated.then(|| {
            InfoBar::new()
                .is_open(true)
                .severity(InfoBarSeverity::Success)
                .title(format!("Updated to {APP_VERSION}"))
                .is_closable(true)
                .on_closed(context.callback(|()| Message::DismissUpdated))
                .into()
        })
    }

    fn idle_view(&self, context: &mut ViewContext<Self>) -> View {
        let mut items: Vec<View> = Vec::new();
        if let Some(notice) = self.updated_notice(context) {
            items.push(notice);
        }
        if let Some(banner) = self.update_banner(context) {
            items.push(banner);
        }
        if let Some(error) = &self.error {
            items.push(error_view(error, context));
        }
        match &self.input {
            None => {
                items.push(
                    StackPanel::new()
                        .spacing(14.0)
                        .margin(Thickness::new(0.0, 44.0, 0.0, 0.0))
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .children((
                            TextBlock::new()
                                .text("Drop a video here")
                                .font_size(18.0)
                                .font_weight(FontWeight::SEMI_BOLD),
                            Button::new()
                                .style(ButtonStyle::Accent)
                                .content("Choose video")
                                .horizontal_content_alignment(HorizontalAlignment::Center)
                                .on_click(context.callback(|()| Message::ChooseVideo)),
                        ))
                        .into(),
                );
            }
            Some(input) => {
                let input_title = file_name(input);
                let input_subtitle = self
                    .input_size
                    .map(format_size_mb)
                    .unwrap_or_else(|| "Unknown size".to_string());
                items.push(file_row(
                    "Video",
                    input_title,
                    input_subtitle,
                    "Change",
                    "Change video",
                    Some(input.display().to_string()),
                    Some(context.callback(|()| Message::ChooseVideo)),
                ));
                let output = self.output.clone().unwrap_or_default();
                let output_title = file_name(&output);
                let output_subtitle = output
                    .parent()
                    .map(|parent| parent.display().to_string())
                    .unwrap_or_default();
                let save_row = file_row(
                    "Save to",
                    output_title,
                    output_subtitle,
                    "Change",
                    "Change save location",
                    Some(output.display().to_string()),
                    (!self.beside_video).then(|| context.callback(|()| Message::ChooseOutput)),
                );
                let beside_video = CheckBox::new()
                    .content("Same folder as the video")
                    .is_checked(self.beside_video)
                    .on_is_checked_changed(context.callback(|checked: Option<bool>| {
                        Message::BesideVideoChanged(checked.unwrap_or(false))
                    }));
                items.push(
                    StackPanel::new()
                        .spacing(4.0)
                        .children((save_row, beside_video))
                        .into(),
                );
                let (trim_title, trim_subtitle) = match self.trim {
                    Some(range) => (
                        format!(
                            "{} to {}",
                            format_trim_time(range.start),
                            format_trim_time(range.end)
                        ),
                        format!("{:.1} s", range.duration()),
                    ),
                    None => ("Full video".to_string(), String::new()),
                };
                items.push(file_row(
                    "Trim",
                    trim_title,
                    trim_subtitle,
                    "Trim",
                    "Trim video",
                    None,
                    Some(context.callback(|()| Message::OpenTrim)),
                ));
                #[cfg(feature = "store")]
                let can_compress = self.output.is_some() && may_start_job(self.store_update_busy());
                #[cfg(not(feature = "store"))]
                let can_compress = self.output.is_some();
                items.push(
                    Button::new()
                        .style(ButtonStyle::Accent)
                        .content("Compress to ~19MB")
                        .horizontal_alignment(HorizontalAlignment::Stretch)
                        .horizontal_content_alignment(HorizontalAlignment::Center)
                        .is_enabled(can_compress)
                        .on_click(context.callback(|()| Message::Compress))
                        .into(),
                );
            }
        }
        StackPanel::new().spacing(16.0).children(items).into()
    }

    fn working_view(
        &self,
        output: &Path,
        percent: Option<u32>,
        cancelling: bool,
        context: &mut ViewContext<Self>,
    ) -> View {
        let mut items: Vec<View> = Vec::new();
        #[cfg(feature = "store")]
        if let Some(banner) = self.update_banner(context) {
            items.push(banner);
        }
        items.push(
            TextBlock::new()
                .text("Compressing")
                .font_size(20.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
        );
        items.push(
            TextBlock::new()
                .text(file_name(output))
                .opacity(0.72)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .into(),
        );
        let percent_text = percent.map(|value| format!("{value}%")).unwrap_or_default();
        items.push(
            TextBlock::new()
                .text(percent_text)
                .font_size(32.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
        );
        items.push(
            ProgressBar::new()
                .minimum(0.0)
                .maximum(100.0)
                .value(percent.map_or(0.0, f64::from))
                .is_indeterminate(percent.is_none())
                .into(),
        );
        items.push(
            Button::new()
                .content(if cancelling {
                    "Cancelling…"
                } else {
                    "Cancel"
                })
                .is_enabled(!cancelling)
                .horizontal_alignment(HorizontalAlignment::Right)
                .on_click(context.callback(|()| Message::Cancel))
                .into(),
        );
        StackPanel::new().spacing(14.0).children(items).into()
    }

    fn done_view(&self, output: &Path, size_mb: f64, context: &mut ViewContext<Self>) -> View {
        let mut items: Vec<View> = Vec::new();
        if let Some(banner) = self.update_banner(context) {
            items.push(banner);
        }
        if let Some(error) = &self.error {
            items.push(error_view(error, context));
        }
        items.push(
            TextBlock::new()
                .text(file_name(output))
                .font_size(16.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .text_trimming(TextTrimming::CharacterEllipsis)
                .tooltip(output.display().to_string()),
        );
        items.push(
            TextBlock::new()
                .text(format!("{size_mb:.2} MB"))
                .font_size(34.0)
                .font_weight(FontWeight::SEMI_BOLD)
                .into(),
        );
        let actions = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                Button::new()
                    .style(ButtonStyle::Accent)
                    .content(if self.copied.is_some() {
                        "Copied"
                    } else {
                        "Copy"
                    })
                    .min_width(80.0)
                    .horizontal_content_alignment(HorizontalAlignment::Center)
                    .on_click(context.callback(|()| Message::CopyVideo)),
                Button::new()
                    .content("Open video")
                    .on_click(context.callback(|()| Message::OpenVideo)),
                Button::new()
                    .content("Show in folder")
                    .on_click(context.callback(|()| Message::ShowInFolder)),
            ));
        items.push(actions.into());
        items.push(
            Button::new()
                .style(ButtonStyle::Subtle)
                .content("Compress another")
                .padding(Thickness::xy(8.0, 4.0))
                .horizontal_alignment(HorizontalAlignment::Left)
                .on_click(context.callback(|()| Message::CompressAnother))
                .into(),
        );
        StackPanel::new().spacing(14.0).children(items).into()
    }
}

fn update_available_banner(
    text: String,
    install_enabled: bool,
    context: &mut ViewContext<CompressApp>,
) -> View {
    let text = TextBlock::new()
        .text(text)
        .font_size(14.0)
        .text_wrapping(TextWrapping::Wrap)
        .vertical_alignment(VerticalAlignment::Center)
        .grid_column(0);
    let actions = StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(8.0)
        .grid_column(1)
        .children((
            Button::new()
                .content("Install update")
                .is_enabled(install_enabled)
                .on_click(context.callback(|()| Message::InstallUpdate)),
            Button::new()
                .style(ButtonStyle::Subtle)
                .content("Later")
                .on_click(context.callback(|()| Message::DismissUpdate)),
        ));
    Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(12.0)
        .children((text, actions))
        .into()
}

fn error_view(error: &UiError, context: &mut ViewContext<CompressApp>) -> View {
    let bar = InfoBar::new()
        .is_open(true)
        .severity(InfoBarSeverity::Error)
        .title(error.title.clone())
        .message(error.message.clone())
        .is_closable(true)
        .on_closed(context.callback(|()| Message::DismissError));
    if error.details.is_empty() {
        return bar.into();
    }
    let details = Expander::new()
        .header("Details")
        .is_expanded(false)
        .content(
            TextBlock::new()
                .text(error.details.clone())
                .font_size(12.0)
                .opacity(0.78)
                .text_wrapping(TextWrapping::Wrap)
                .is_text_selection_enabled(true),
        );
    StackPanel::new()
        .spacing(8.0)
        .children((bar, details))
        .into()
}

/// Without `on_click` the row is dimmed and its button disabled.
fn file_row(
    label: &str,
    title: String,
    subtitle: String,
    button_text: &str,
    automation_name: &str,
    tooltip: Option<String>,
    on_click: Option<Callback<()>>,
) -> View {
    let label_view = TextBlock::new().text(label).font_size(12.0).opacity(0.72);
    let mut title_view: View = TextBlock::new()
        .text(title)
        .font_size(16.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .text_trimming(TextTrimming::CharacterEllipsis)
        .into();
    let mut subtitle_view: View = TextBlock::new()
        .text(subtitle)
        .font_size(12.0)
        .opacity(0.72)
        .text_trimming(TextTrimming::CharacterEllipsis)
        .into();
    if let Some(tooltip) = tooltip {
        title_view = title_view.tooltip(tooltip.clone());
        subtitle_view = subtitle_view.tooltip(tooltip);
    }
    let text_block = StackPanel::new()
        .spacing(2.0)
        .grid_column(0)
        .opacity(if on_click.is_some() { 1.0 } else { 0.6 })
        .children((label_view, title_view, subtitle_view));
    let mut button = Button::new()
        .content(button_text)
        .automation_name(automation_name)
        .grid_column(1)
        .vertical_alignment(VerticalAlignment::Center)
        .is_enabled(on_click.is_some());
    if let Some(on_click) = on_click {
        button = button.on_click(on_click);
    }
    Grid::new()
        .columns([GridLength::STAR, GridLength::Auto])
        .column_spacing(12.0)
        .children((text_block, button))
        .into()
}

// ---------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------

fn worker_job(
    ffmpeg: PathBuf,
    input: PathBuf,
    output: PathBuf,
    trim: Option<TrimRange>,
    cancel: CancelFlag,
    completion: ComponentCompletion<Message>,
) {
    let emit = |event: WorkerEvent| {
        let _ = completion.clone().complete(Message::Worker(event));
    };
    if !input.is_file() {
        emit(WorkerEvent::Failed {
            kind: FailKind::ReadVideo,
            details: format!("Input file not found: {}", input.display()),
        });
        return;
    }
    if same_file_path(&input, &output) {
        emit(WorkerEvent::Failed {
            kind: FailKind::SaveOutput,
            details: "Choose a save location different from the source file.".to_string(),
        });
        return;
    }
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }

    if trim.is_none()
        && should_copy_source(&input)
        && get_video_duration(&ffmpeg, &input).is_ok()
        && copy_or_remux(&ffmpeg, &input, &output)
    {
        if cancel.is_cancelled() {
            remove_partial_output(&output);
            emit(WorkerEvent::Cancelled);
            return;
        }
        match fs::metadata(&output) {
            Ok(meta) => emit(WorkerEvent::Done {
                output,
                size_mb: meta.len() as f64 / (1024.0 * 1024.0),
            }),
            Err(error) => emit(WorkerEvent::Failed {
                kind: FailKind::SaveOutput,
                details: error.to_string(),
            }),
        }
        return;
    }
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }

    let video = match get_video_info(&ffmpeg, &input) {
        Ok(info) if info.duration > 0.0 && info.duration.is_finite() => info,
        Ok(_) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::ReadVideo,
                details: "Reported duration is zero.".to_string(),
            });
            return;
        }
        Err(error) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::ReadVideo,
                details: error.to_string(),
            });
            return;
        }
    };
    let source_duration = video.duration;
    let (clip_duration, effective_trim) = match trim {
        Some(range) => {
            let start = range.start.clamp(0.0, source_duration);
            let end = range.end.clamp(start, source_duration);
            let duration = end - start;
            if duration < 0.05 {
                emit(WorkerEvent::Failed {
                    kind: FailKind::Internal,
                    details: "Trim range is empty.".to_string(),
                });
                return;
            }
            (duration, Some(TrimRange { start, end }))
        }
        None => (source_duration, None),
    };
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }

    let encoder = detect_h264_encoder(&ffmpeg);
    let job = EncodeJob {
        ffmpeg,
        input,
        output,
        duration: clip_duration,
        options: EncodeOptions {
            encoder,
            resolution: video.resolution,
            cpus: available_cpus(),
            ..EncodeOptions::default()
        },
        trim: effective_trim,
    };
    match job.plan() {
        Ok(_) => {}
        Err(CoreError::TooLong) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::TooLong,
                details: String::new(),
            });
            return;
        }
        Err(error) => {
            emit(WorkerEvent::Failed {
                kind: FailKind::Internal,
                details: error.to_string(),
            });
            return;
        }
    }
    if cancel.is_cancelled() {
        emit(WorkerEvent::Cancelled);
        return;
    }
    if clip_duration > MAX_WARN_DURATION_SECONDS {
        emit(WorkerEvent::NeedsConfirm { job });
        return;
    }
    run_encoding_worker(job, cancel, completion);
}

fn run_encoding_worker(
    job: EncodeJob,
    cancel: CancelFlag,
    completion: ComponentCompletion<Message>,
) {
    let outcome = job.run(&cancel, |percent| {
        let _ = completion
            .clone()
            .complete(Message::Worker(WorkerEvent::Progress(percent)));
    });
    let event = match outcome {
        RunOutcome::Done { size_mb } => WorkerEvent::Done {
            output: job.output,
            size_mb,
        },
        RunOutcome::Cancelled => WorkerEvent::Cancelled,
        RunOutcome::Failed { code, details } => {
            let kind = classify_failure(&details);
            let details = if details.is_empty() {
                match code {
                    Some(code) => format!("FFmpeg exited with code {code}."),
                    None => "FFmpeg exited without an error message.".to_string(),
                }
            } else {
                details
            };
            WorkerEvent::Failed { kind, details }
        }
    };
    let _ = completion.complete(Message::Worker(event));
}

fn trim_prepare_worker(
    session: u64,
    ffmpeg: PathBuf,
    input: PathBuf,
    existing: Option<TrimRange>,
    completion: ComponentCompletion<Message>,
) {
    let emit = |message: Message| {
        let _ = completion.clone().complete(message);
    };
    if !input.is_file() {
        emit(Message::TrimFailed {
            session,
            kind: FailKind::ReadVideo,
            details: format!("Input file not found: {}", input.display()),
        });
        return;
    }
    let duration = match get_video_duration(&ffmpeg, &input) {
        Ok(duration) if duration > 0.0 && duration.is_finite() => duration,
        Ok(_) => {
            emit(Message::TrimFailed {
                session,
                kind: FailKind::ReadVideo,
                details: "Reported duration is zero.".to_string(),
            });
            return;
        }
        Err(error) => {
            emit(Message::TrimFailed {
                session,
                kind: FailKind::ReadVideo,
                details: error.to_string(),
            });
            return;
        }
    };
    let (start, end) = match existing {
        Some(range) => {
            let start = range.start.clamp(0.0, (duration - MIN_TRIM_SPAN).max(0.0));
            let end = range
                .end
                .clamp((start + MIN_TRIM_SPAN).min(duration), duration);
            (start, end)
        }
        None => (0.0, duration),
    };

    let player = Player::open(&input, start).ok();
    emit(Message::TrimReady {
        session,
        duration,
        start,
        end,
        player,
    });
}

fn classify_failure(details: &str) -> FailKind {
    let lower = details.to_ascii_lowercase();
    if lower.contains("permission denied")
        || lower.contains("error opening output")
        || lower.contains("could not open file")
        || lower.contains("no space left")
    {
        FailKind::SaveOutput
    } else {
        FailKind::EncodeFailed
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn dropped_path(data: DroppedData) -> Message {
    match data {
        DroppedData::StorageItems(items) => items
            .into_iter()
            .find_map(|item| {
                let path = PathBuf::from(item.path);
                path.is_file().then_some(path)
            })
            .map_or(Message::Dropped(None), |path| Message::Dropped(Some(path))),
        _ => Message::Dropped(None),
    }
}

fn drag_active(kind: DragKind) -> Message {
    Message::DragActive(matches!(kind, DragKind::StorageItems))
}

fn normalize_output(mut path: PathBuf) -> PathBuf {
    let is_mp4 = path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"));
    if !is_mp4 {
        path.set_extension("mp4");
    }
    path
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn format_size_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn format_trim_time(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    let minutes = tenths / 600;
    let secs = (tenths % 600) as f64 / 10.0;
    format!("{minutes}:{secs:04.1}")
}

/// Puts the window above the others without taking the keyboard focus. The installer opens the app
/// from the background, where Windows would leave it behind the current window. With
/// SWP_NOACTIVATE the second call would put it back there.
fn raise_window(window: *mut std::ffi::c_void) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };
    for order in [HWND_TOPMOST, HWND_NOTOPMOST] {
        unsafe {
            SetWindowPos(window, order, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        }
    }
}

/// Starts the update; the installer or its helper reopens this app when it ends.
#[cfg(not(feature = "store"))]
fn launch_installer(msi: &Path) -> Result<(), String> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    let app = std::env::current_exe().map_err(|error| error.to_string())?;
    // This window is about to close; let the permission prompt and the reopened app come forward.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
    }
    install_update(msi, &app)
}

#[cfg(not(feature = "store"))]
fn update_dest_path() -> PathBuf {
    std::env::temp_dir()
        .join("BornCompressUpdate")
        .join("BornCompress-Setup.msi")
}

fn asset_path(file: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("assets").join("brand").join(file));
        candidates.push(dir.join("../../../assets/brand").join(file));
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../assets/brand")
            .join(file),
    );
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .and_then(|path| std::path::absolute(path).ok())
}

fn open_with_shell(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let file: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize > 32 {
        Ok(())
    } else {
        Err(format!("ShellExecuteW returned {}.", result as isize))
    }
}

fn explorer_select_arg(path: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(path.as_os_str());
    arg.push("\"");
    arg
}

fn show_in_folder(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    Command::new("explorer.exe")
        .raw_arg(explorer_select_arg(path))
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn parse_startup(args: impl Iterator<Item = std::ffi::OsString>) -> Startup {
    let mut path = None;
    let mut update = None;
    for arg in args {
        let text = arg.to_string_lossy();
        #[cfg(not(feature = "store"))]
        if let Some(code) = text.strip_prefix(UPDATE_FAILED_ARG) {
            update = Some(UpdateOutcome::Failed(code.parse().unwrap_or(-1)));
            continue;
        }
        if arg == UPDATED_ARG {
            update = Some(UpdateOutcome::Installed);
        } else if path.is_none() && !text.starts_with("--") {
            path = Some(PathBuf::from(arg));
        }
    }
    Startup { path, update }
}

fn main() {
    let startup = parse_startup(std::env::args_os().skip(1));
    windows_reactor::App::run_component::<CompressApp>(startup).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

    #[test]
    fn startup_reads_the_update_result() {
        let parse = |args: &[&str]| parse_startup(args.iter().map(OsString::from));
        assert_eq!(parse(&[]).update, None);
        assert_eq!(parse(&["--updated"]).update, Some(UpdateOutcome::Installed));
        #[cfg(not(feature = "store"))]
        assert_eq!(
            parse(&["--update-failed=1602"]).update,
            Some(UpdateOutcome::Failed(1602))
        );
        let video = parse(&["clip.mp4"]);
        assert_eq!(video.path, Some(PathBuf::from("clip.mp4")));
        assert_eq!(video.update, None);
    }

    #[cfg(feature = "store")]
    #[test]
    fn shared_encode_lock_blocks_only_for_busy_or_install() {
        assert_eq!(shared_encode_lock(true, || Ok(7)), Ok(Some(7)));
        assert_eq!(
            shared_encode_lock(true, || Err::<u8, _>(ActivityLockError::Unavailable)),
            Ok(None)
        );
        assert_eq!(
            shared_encode_lock(true, || Err::<u8, _>(ActivityLockError::Busy)),
            Err(())
        );
        assert_eq!(
            shared_encode_lock(false, || -> Result<u8, ActivityLockError> {
                panic!("must not try the lock when an install is active")
            }),
            Err(())
        );
    }

    #[cfg(feature = "store")]
    #[test]
    fn install_lock_errors_distinguish_busy_and_unavailable() {
        assert_eq!(store_issue(ActivityLockError::Busy), StoreIssue::Busy);
        assert_eq!(
            store_issue(ActivityLockError::Unavailable),
            StoreIssue::Unavailable
        );
        assert_eq!(
            store_issue_text(StoreIssue::Busy),
            (BUSY_TITLE, BUSY_MESSAGE)
        );
        assert_eq!(
            store_issue_text(StoreIssue::Unavailable),
            (LOCK_UNAVAILABLE_TITLE, LOCK_UNAVAILABLE_MESSAGE)
        );
    }

    #[test]
    fn explorer_select_argument_quotes_only_the_path() {
        let spaced = explorer_select_arg(Path::new(
            r"C:\Users\test\My Videos\clip_compressed_19mb.mp4",
        ));
        assert_eq!(
            spaced,
            OsString::from(r#"/select,"C:\Users\test\My Videos\clip_compressed_19mb.mp4""#)
        );
        let thai = explorer_select_arg(Path::new(r"C:\คลิป\clip.mp4"));
        assert_eq!(thai.to_string_lossy(), r#"/select,"C:\คลิป\clip.mp4""#);
    }
}
