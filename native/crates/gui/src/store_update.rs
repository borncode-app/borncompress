//! Microsoft Store package update check and install for the Store build.

use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

use borncompress_core::{
    StoreUpdateFinish, StoreUpdateState, UPDATED_ARG, clear_store_update_version,
    remember_store_update_version, store_update_finish,
};
#[cfg(debug_assertions)]
use borncompress_core::{StoreUpdateProgress, env_flag};
#[cfg(debug_assertions)]
use std::sync::Arc;
#[cfg(debug_assertions)]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(debug_assertions)]
use std::thread;

use windows::Foundation::Collections::{IIterable, IVectorView};
use windows::Foundation::{
    AsyncOperationCompletedHandler, AsyncOperationProgressHandler,
    AsyncOperationWithProgressCompletedHandler, AsyncStatus, IAsyncOperation,
    IAsyncOperationWithProgress,
};
use windows::Services::Store::{
    StoreContext, StorePackageUpdate, StorePackageUpdateResult, StorePackageUpdateStatus,
};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Recovery::{
    RESTART_NO_CRASH, RESTART_NO_HANG, RegisterApplicationRestart, UnregisterApplicationRestart,
};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Shell::IInitializeWithWindow;
use windows::core::{Interface, PCWSTR};
use windows_reactor::ComponentCompletion;

use crate::Message;

pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const ACTIVITY_MUTEX: &str = "Local\\BornCompress.EncodeOrUpdate";
#[cfg(debug_assertions)]
const SIMULATE_ENV: &str = "BORNCOMPRESS_STORE_UPDATE_SIMULATE";
#[cfg(debug_assertions)]
const LEGACY_SIMULATE_ENV: &str = "BORNCODE_STORE_UPDATE_SIMULATE";

#[cfg(debug_assertions)]
macro_rules! debug_log {
    ($($arg:tt)*) => {
        eprintln!("[store] {}", format_args!($($arg)*));
    };
}

#[cfg(not(debug_assertions))]
macro_rules! debug_log {
    ($($arg:tt)*) => {};
}

/// Cross-instance guard shared with other Store-build windows (compression or Store install).
pub struct ActivityLock {
    handle: HANDLE,
}

impl ActivityLock {
    pub fn acquire() -> Option<Self> {
        let name: Vec<u16> = ACTIVITY_MUTEX.encode_utf16().chain(Some(0)).collect();
        let handle = unsafe { CreateMutexW(None, false, PCWSTR::from_raw(name.as_ptr())) }.ok()?;
        let wait = unsafe { WaitForSingleObject(handle, 0) };
        if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
            Some(Self { handle })
        } else {
            unsafe {
                let _ = CloseHandle(handle);
            }
            None
        }
    }
}

impl Drop for ActivityLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.handle);
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SimulateMode {
    Available,
    Error,
    Installing,
}

#[derive(Clone)]
pub struct StoreUpdate {
    inner: StoreUpdateInner,
}

#[derive(Clone)]
enum StoreUpdateInner {
    Real {
        context: StoreContext,
        updates: Vec<StorePackageUpdate>,
    },
    #[cfg(debug_assertions)]
    Simulated(SimulateMode),
}

#[cfg(debug_assertions)]
pub fn simulated() -> Option<StoreUpdate> {
    let value = env_flag(SIMULATE_ENV, LEGACY_SIMULATE_ENV)?;
    let mode = match value.trim().to_ascii_lowercase().as_str() {
        "1" | "available" | "simulate" => SimulateMode::Available,
        "error" => SimulateMode::Error,
        "installing" => SimulateMode::Installing,
        _ => return None,
    };
    Some(StoreUpdate {
        inner: StoreUpdateInner::Simulated(mode),
    })
}

/// Store update check prepared on the UI thread.
///
/// The completion handler only signals the channel; results are read on the UI thread.
pub struct StoreCheck {
    context: StoreContext,
    operation: IAsyncOperation<IVectorView<StorePackageUpdate>>,
    receiver: Option<mpsc::Receiver<()>>,
}

impl StoreCheck {
    /// Moves the completion-signal receiver to the worker waiting for the 10-second timeout.
    pub fn take_receiver(&mut self) -> Option<mpsc::Receiver<()>> {
        self.receiver.take()
    }

    /// Runs on the UI thread after the completion signal arrives.
    pub fn finish(self) -> Option<StoreUpdate> {
        let Self {
            context,
            operation,
            receiver: _,
        } = self;
        let result = match operation.Status() {
            Ok(status) if status == AsyncStatus::Completed => match operation.GetResults() {
                Ok(view) => copy_updates(&view),
                Err(error) => {
                    debug_log!(
                        "Store update check result failed: HRESULT 0x{:08X}",
                        error.code().0 as u32
                    );
                    None
                }
            },
            Ok(status) => {
                debug_log!("Store update check ended with status {:?}", status);
                None
            }
            Err(error) => {
                debug_log!(
                    "Store update check status failed: HRESULT 0x{:08X}",
                    error.code().0 as u32
                );
                None
            }
        };
        drop(operation);
        let updates = result.filter(|updates| {
            if updates.is_empty() {
                debug_log!("Store update check found no updates");
                false
            } else {
                debug_log!("Store update check found {} update(s)", updates.len());
                true
            }
        })?;
        Some(StoreUpdate {
            inner: StoreUpdateInner::Real { context, updates },
        })
    }

    /// Runs on the UI thread when the completion signal did not arrive in time.
    pub fn timeout(self) {
        debug_log!("Store update check timed out");
        if let Err(error) = self.operation.Cancel() {
            debug_log!(
                "Store update check cancel failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
        }
        drop(self);
    }
}

/// Builds the Store update check on the UI thread (inside `context.run_window`).
pub fn prepare_check(window: *mut c_void) -> Option<StoreCheck> {
    let context = match StoreContext::GetDefault() {
        Ok(context) => context,
        Err(error) => {
            debug_log!(
                "StoreContext.GetDefault failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
            return None;
        }
    };
    let initializer = match context.cast::<IInitializeWithWindow>() {
        Ok(initializer) => initializer,
        Err(error) => {
            debug_log!(
                "IInitializeWithWindow cast failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
            return None;
        }
    };
    if let Err(error) = unsafe { initializer.Initialize(HWND(window)) } {
        debug_log!(
            "IInitializeWithWindow failed: HRESULT 0x{:08X}",
            error.code().0 as u32
        );
        return None;
    }
    let operation = match context.GetAppAndOptionalStorePackageUpdatesAsync() {
        Ok(operation) => operation,
        Err(error) => {
            debug_log!(
                "GetAppAndOptionalStorePackageUpdatesAsync failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
            return None;
        }
    };
    let (sender, receiver) = mpsc::channel();
    let handler =
        AsyncOperationCompletedHandler::<IVectorView<StorePackageUpdate>>::new(move |_, _| {
            let _ = sender.send(());
            Ok(())
        });
    if let Err(error) = operation.SetCompleted(&handler) {
        debug_log!(
            "Store update check SetCompleted failed: HRESULT 0x{:08X}",
            error.code().0 as u32
        );
        let _ = operation.Cancel();
        return None;
    }
    Some(StoreCheck {
        context,
        operation,
        receiver: Some(receiver),
    })
}

fn copy_updates(view: &IVectorView<StorePackageUpdate>) -> Option<Vec<StorePackageUpdate>> {
    let size = view.Size().ok()?;
    let mut updates = Vec::with_capacity(size as usize);
    for index in 0..size {
        updates.push(view.GetAt(index).ok()?);
    }
    Some(updates)
}

#[derive(Clone)]
pub enum StoreUpdateOperation {
    Real(IAsyncOperationWithProgress<StorePackageUpdateResult, StorePackageUpdateStatus>),
    #[cfg(debug_assertions)]
    Simulated(Arc<AtomicBool>),
}

impl StoreUpdateOperation {
    pub fn cancel(&self) {
        match self {
            Self::Real(operation) => {
                if let Err(error) = operation.Cancel() {
                    debug_log!(
                        "Store update cancel failed: HRESULT 0x{:08X}",
                        error.code().0 as u32
                    );
                }
            }
            #[cfg(debug_assertions)]
            Self::Simulated(cancel) => cancel.store(true, Ordering::SeqCst),
        }
    }

    /// Reads a terminal result on the UI thread; `None` while the operation is still running.
    pub fn terminal_finish(&self) -> Option<StoreUpdateFinish> {
        match self {
            Self::Real(operation) => finish_from_operation(operation),
            #[cfg(debug_assertions)]
            Self::Simulated(_) => None,
        }
    }
}

/// Starts the Store request on the UI thread; the returned operation can cancel it.
pub fn start(
    window: *mut c_void,
    update: StoreUpdate,
    completion: ComponentCompletion<Message>,
) -> Result<StoreUpdateOperation, StoreUpdateFinish> {
    match update.inner {
        StoreUpdateInner::Real { context, updates } => {
            start_real(window, context, updates, completion)
        }
        #[cfg(debug_assertions)]
        StoreUpdateInner::Simulated(mode) => Ok(start_simulated(mode, completion)),
    }
}

fn start_real(
    window: *mut c_void,
    context: StoreContext,
    updates: Vec<StorePackageUpdate>,
    completion: ComponentCompletion<Message>,
) -> Result<StoreUpdateOperation, StoreUpdateFinish> {
    let initializer = match context.cast::<IInitializeWithWindow>() {
        Ok(initializer) => initializer,
        Err(error) => {
            debug_log!(
                "Store update IInitializeWithWindow cast failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
            return Err(StoreUpdateFinish::failed_other(Some(error.code().0)));
        }
    };
    if let Err(error) = unsafe { initializer.Initialize(HWND(window)) } {
        debug_log!(
            "Store update IInitializeWithWindow failed: HRESULT 0x{:08X}",
            error.code().0 as u32
        );
        return Err(StoreUpdateFinish::failed_other(Some(error.code().0)));
    }
    let iterable: IIterable<StorePackageUpdate> =
        IIterable::from(updates.into_iter().map(Some).collect::<Vec<_>>());
    if let Err(error) = remember_store_update_version(env!("CARGO_PKG_VERSION")) {
        debug_log!("Could not record Store update version: {error}");
    }
    register_restart();
    let operation = match context.RequestDownloadAndInstallStorePackageUpdatesAsync(&iterable) {
        Ok(operation) => operation,
        Err(error) => {
            debug_log!(
                "RequestDownloadAndInstallStorePackageUpdatesAsync failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
            unregister_restart();
            let _ = clear_store_update_version();
            return Err(StoreUpdateFinish::failed_other(Some(error.code().0)));
        }
    };
    let progress_completion = completion.clone();
    let progress = AsyncOperationProgressHandler::<
        StorePackageUpdateResult,
        StorePackageUpdateStatus,
    >::new(move |_, status| {
        let state = StoreUpdateState::from_raw(status.PackageUpdateState.0);
        if let Some(progress) = state.progress(status.PackageDownloadProgress) {
            let _ = progress_completion
                .clone()
                .complete(Message::StoreUpdateProgress(progress));
        }
        Ok(())
    });
    if let Err(error) = operation.SetProgress(&progress) {
        debug_log!(
            "Store update SetProgress failed: HRESULT 0x{:08X}",
            error.code().0 as u32
        );
    }
    let completed = AsyncOperationWithProgressCompletedHandler::<
        StorePackageUpdateResult,
        StorePackageUpdateStatus,
    >::new(move |_, _| {
        let _ = completion.clone().complete(Message::StoreUpdateCompleted);
        Ok(())
    });
    if let Err(error) = operation.SetCompleted(&completed) {
        debug_log!(
            "Store update SetCompleted failed: HRESULT 0x{:08X}",
            error.code().0 as u32
        );
        let _ = operation.Cancel();
        unregister_restart();
        let _ = clear_store_update_version();
        return Err(StoreUpdateFinish::failed_other(Some(error.code().0)));
    }
    Ok(StoreUpdateOperation::Real(operation))
}

fn finish_from_operation(
    operation: &IAsyncOperationWithProgress<StorePackageUpdateResult, StorePackageUpdateStatus>,
) -> Option<StoreUpdateFinish> {
    let status = match operation.Status() {
        Ok(status) => status,
        Err(error) => {
            debug_log!(
                "Store update status failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
            return Some(StoreUpdateFinish::failed_other(Some(error.code().0)));
        }
    };
    if status == AsyncStatus::Started {
        return None;
    }
    if status == AsyncStatus::Canceled {
        return Some(StoreUpdateFinish::Canceled);
    }
    let finish = match operation.GetResults() {
        Ok(result) => match result.OverallState() {
            Ok(state) => store_update_finish(state.0),
            Err(error) => {
                debug_log!(
                    "Store update OverallState failed: HRESULT 0x{:08X}",
                    error.code().0 as u32
                );
                StoreUpdateFinish::failed_other(Some(error.code().0))
            }
        },
        Err(error) => {
            debug_log!(
                "Store update operation failed: HRESULT 0x{:08X}",
                error.code().0 as u32
            );
            StoreUpdateFinish::failed_other(Some(error.code().0))
        }
    };
    Some(finish)
}

fn register_restart() {
    let command_line: Vec<u16> = UPDATED_ARG.encode_utf16().chain(Some(0)).collect();
    if let Err(error) = unsafe {
        RegisterApplicationRestart(
            PCWSTR::from_raw(command_line.as_ptr()),
            RESTART_NO_CRASH | RESTART_NO_HANG,
        )
    } {
        debug_log!(
            "RegisterApplicationRestart failed: HRESULT 0x{:08X}",
            error.code().0 as u32
        );
    }
}

/// Removes the restart registration; safe to call repeatedly or when nothing is registered.
pub fn unregister_restart() {
    if let Err(error) = unsafe { UnregisterApplicationRestart() } {
        debug_log!(
            "UnregisterApplicationRestart failed: HRESULT 0x{:08X}",
            error.code().0 as u32
        );
    }
}

#[cfg(debug_assertions)]
fn start_simulated(
    mode: SimulateMode,
    completion: ComponentCompletion<Message>,
) -> StoreUpdateOperation {
    let cancel = Arc::new(AtomicBool::new(false));
    let operation = StoreUpdateOperation::Simulated(Arc::clone(&cancel));
    thread::spawn(move || {
        let steps: &[u32] = match mode {
            SimulateMode::Available | SimulateMode::Error => &[15, 40, 65, 82, 96],
            SimulateMode::Installing => &[15, 40, 65, 82, 90],
        };
        for &percent in steps {
            if !simulated_wait(&cancel, Duration::from_millis(350)) {
                let _ =
                    completion.complete(Message::StoreUpdateFinished(StoreUpdateFinish::Canceled));
                return;
            }
            let progress = StoreUpdateProgress {
                percent,
                installing: percent >= 80,
            };
            if !completion
                .clone()
                .complete(Message::StoreUpdateProgress(progress))
            {
                return;
            }
        }
        match mode {
            SimulateMode::Available => {
                let _ =
                    completion.complete(Message::StoreUpdateFinished(StoreUpdateFinish::Canceled));
            }
            SimulateMode::Error => {
                let _ = completion.complete(Message::StoreUpdateFinished(
                    StoreUpdateFinish::failed_other(Some(0x8007_0005_u32 as i32)),
                ));
            }
            SimulateMode::Installing => {
                while !cancel.load(Ordering::SeqCst) {
                    thread::sleep(Duration::from_millis(50));
                }
                let _ =
                    completion.complete(Message::StoreUpdateFinished(StoreUpdateFinish::Canceled));
            }
        }
    });
    operation
}

#[cfg(debug_assertions)]
fn simulated_wait(cancel: &AtomicBool, duration: Duration) -> bool {
    let mut remaining = duration;
    while remaining > Duration::ZERO {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        let step = remaining.min(Duration::from_millis(50));
        thread::sleep(step);
        remaining = remaining.saturating_sub(step);
    }
    !cancel.load(Ordering::SeqCst)
}
