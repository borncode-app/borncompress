//! Microsoft Store package update check and install for the Store build.

use std::ffi::c_void;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

#[cfg(debug_assertions)]
use borncompress_core::env_flag;
use borncompress_core::{StoreUpdateFinish, StoreUpdateState, UPDATED_ARG, store_update_finish};
use windows::Foundation::AsyncOperationProgressHandler;
use windows::Foundation::Collections::{IIterable, IVectorView};
use windows::Services::Store::{
    StoreContext, StorePackageUpdate, StorePackageUpdateResult, StorePackageUpdateStatus,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Recovery::{
    RESTART_NO_CRASH, RESTART_NO_HANG, RegisterApplicationRestart,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::Win32::UI::Shell::IInitializeWithWindow;
use windows::core::{Interface, PCWSTR};
use windows_reactor::ComponentCompletion;

use crate::Message;

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(debug_assertions)]
const SIMULATE_ENV: &str = "BORNCOMPRESS_STORE_UPDATE_SIMULATE";
#[cfg(debug_assertions)]
const LEGACY_SIMULATE_ENV: &str = "BORNCODE_STORE_UPDATE_SIMULATE";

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
    Simulated,
}

#[cfg(debug_assertions)]
pub fn simulated() -> Option<StoreUpdate> {
    let value = env_flag(SIMULATE_ENV, LEGACY_SIMULATE_ENV)?;
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "available" | "simulate"
    )
    .then_some(StoreUpdate {
        inner: StoreUpdateInner::Simulated,
    })
}

/// Runs on a worker thread. Any failure or timeout is silent.
pub fn check_for_update(hwnd: usize) -> Option<StoreUpdate> {
    let _apartment = Apartment::initialize()?;
    let context = StoreContext::GetDefault().ok()?;
    let initializer = context.cast::<IInitializeWithWindow>().ok()?;
    unsafe { initializer.Initialize(HWND(hwnd as *mut c_void)).ok()? };
    let operation = context.GetAppAndOptionalStorePackageUpdatesAsync().ok()?;
    let (sender, receiver) = mpsc::channel();
    operation
        .when(move |result| {
            let updates = result.ok().and_then(|view| copy_updates(&view));
            let _ = sender.send(updates);
        })
        .ok()?;
    let updates = match receiver.recv_timeout(CHECK_TIMEOUT) {
        Ok(Some(updates)) if !updates.is_empty() => updates,
        _ => return None,
    };
    Some(StoreUpdate {
        inner: StoreUpdateInner::Real { context, updates },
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

/// Calls the Store request from the UI thread, after associating the owner window.
/// The operation itself is awaited on a worker thread.
pub fn start(
    window: *mut c_void,
    update: StoreUpdate,
    completion: ComponentCompletion<Message>,
) -> Result<(), String> {
    match update.inner {
        StoreUpdateInner::Real { context, updates } => {
            start_real(window, context, updates, completion)
        }
        #[cfg(debug_assertions)]
        StoreUpdateInner::Simulated => {
            start_simulated(completion);
            Ok(())
        }
    }
}

fn start_real(
    window: *mut c_void,
    context: StoreContext,
    updates: Vec<StorePackageUpdate>,
    completion: ComponentCompletion<Message>,
) -> Result<(), String> {
    let initializer = context
        .cast::<IInitializeWithWindow>()
        .map_err(|error| error.to_string())?;
    unsafe {
        initializer
            .Initialize(HWND(window))
            .map_err(|error| error.to_string())?;
    }
    register_restart();
    let iterable: IIterable<StorePackageUpdate> =
        IIterable::from(updates.into_iter().map(Some).collect::<Vec<_>>());
    let operation = context
        .RequestDownloadAndInstallStorePackageUpdatesAsync(&iterable)
        .map_err(|error| error.to_string())?;
    let progress_completion = completion.clone();
    let progress = AsyncOperationProgressHandler::<
        StorePackageUpdateResult,
        StorePackageUpdateStatus,
    >::new(move |_, status| {
        let state = StoreUpdateState::from_raw(status.PackageUpdateState.0);
        if let Some(percent) = state.percent(status.PackageDownloadProgress) {
            let _ = progress_completion
                .clone()
                .complete(Message::UpdateProgress(percent));
        }
        Ok(())
    });
    let _ = operation.SetProgress(&progress);
    thread::spawn(move || {
        let _apartment = Apartment::initialize();
        let finish = match operation.join() {
            Ok(result) => result
                .OverallState()
                .map(|state| store_update_finish(state.0))
                .unwrap_or(StoreUpdateFinish::Failed(
                    borncompress_core::StoreUpdateFailure::Other,
                )),
            Err(_) => StoreUpdateFinish::Failed(borncompress_core::StoreUpdateFailure::Other),
        };
        let _ = completion.complete(Message::StoreUpdateFinished(finish));
    });
    Ok(())
}

fn register_restart() {
    let command_line: Vec<u16> = UPDATED_ARG.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let _ = RegisterApplicationRestart(
            PCWSTR::from_raw(command_line.as_ptr()),
            RESTART_NO_CRASH | RESTART_NO_HANG,
        );
    }
}

#[cfg(debug_assertions)]
fn start_simulated(completion: ComponentCompletion<Message>) {
    thread::spawn(move || {
        for percent in [15, 40, 65, 90] {
            thread::sleep(Duration::from_millis(350));
            let _ = completion
                .clone()
                .complete(Message::UpdateProgress(percent));
        }
        thread::sleep(Duration::from_millis(350));
        let _ = completion.complete(Message::StoreUpdateFinished(StoreUpdateFinish::Canceled));
    });
}

struct Apartment;

impl Apartment {
    fn initialize() -> Option<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
            .ok()
            .map(|()| Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}
