//! Closes the confirmation dialog before the window.
//!
//! WinUI crashes (access violation in Microsoft.ui.xaml.dll) when a window closes while a
//! `ContentDialog` is open, and windows-reactor has no hook for a close request. While the dialog
//! is open, a window subclass turns the first `WM_CLOSE` into `Message::CloseRequested`.

use std::cell::RefCell;

use windows_reactor::ComponentCompletion;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_NCDESTROY};

use crate::Message;

const SUBCLASS_ID: usize = 1;

thread_local! {
    static ARMED: RefCell<Option<ComponentCompletion<Message>>> = const { RefCell::new(None) };
}

/// Call on the UI thread when the dialog opens. Installing the subclass again is harmless.
pub fn arm(window: HWND, completion: ComponentCompletion<Message>) {
    if unsafe { SetWindowSubclass(window, Some(subclass), SUBCLASS_ID, 0) } != 0 {
        ARMED.with_borrow_mut(|armed| *armed = Some(completion));
    }
}

/// Call when the dialog has closed; the window then closes as usual.
pub fn disarm() {
    ARMED.with_borrow_mut(|armed| *armed = None);
}

unsafe extern "system" fn subclass(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if message == WM_CLOSE
        && let Some(completion) = ARMED.with_borrow_mut(Option::take)
    {
        let _ = completion.complete(Message::CloseRequested);
        return 0;
    }
    unsafe {
        if message == WM_NCDESTROY {
            RemoveWindowSubclass(window, Some(subclass), SUBCLASS_ID);
        }
        DefSubclassProc(window, message, wparam, lparam)
    }
}
