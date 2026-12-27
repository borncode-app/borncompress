//! Puts a file on the clipboard the way Explorer does, so it can be pasted as an attachment.

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_HDROP;

/// Size of the `DROPFILES` header that precedes the path list.
const HEADER_SIZE: u32 = 20;

/// Replaces the clipboard content with `path`. `window` becomes the clipboard owner.
pub fn copy_file(window: *mut c_void, path: &Path) -> Result<(), String> {
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    if !path.is_file() {
        return Err(format!("File not found: {}", path.display()));
    }
    let data = drop_files(&path);
    open(window)?;
    let result = unsafe {
        if EmptyClipboard() == 0 {
            Err(last_error())
        } else {
            set_data(&data)
        }
    };
    unsafe {
        CloseClipboard();
    }
    result
}

/// Another program can hold the clipboard for a moment.
fn open(window: *mut c_void) -> Result<(), String> {
    for attempt in 0..10 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(20));
        }
        if unsafe { OpenClipboard(window) } != 0 {
            return Ok(());
        }
    }
    Err(last_error())
}

/// Needs an open clipboard. Windows owns the memory once `SetClipboardData` succeeds.
unsafe fn set_data(data: &[u8]) -> Result<(), String> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if memory.is_null() {
            return Err(last_error());
        }
        let target = GlobalLock(memory).cast::<u8>();
        if target.is_null() {
            let error = last_error();
            GlobalFree(memory);
            return Err(error);
        }
        ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        GlobalUnlock(memory);
        if SetClipboardData(u32::from(CF_HDROP), memory).is_null() {
            let error = last_error();
            GlobalFree(memory);
            return Err(error);
        }
    }
    Ok(())
}

/// `DROPFILES` with one UTF-16 path; the list ends with an empty string.
fn drop_files(path: &Path) -> Vec<u8> {
    let mut data = Vec::new();
    // pFiles, pt.x, pt.y, fNC, fWide
    for field in [HEADER_SIZE, 0, 0, 0, 1] {
        data.extend_from_slice(&field.to_le_bytes());
    }
    for unit in path.as_os_str().encode_wide().chain([0, 0]) {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    data
}

fn last_error() -> String {
    std::io::Error::last_os_error().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drop_files_holds_one_wide_path() {
        let path = r"C:\คลิป\my clip.mp4";
        let data = drop_files(Path::new(path));
        assert_eq!(data[..4], HEADER_SIZE.to_le_bytes());
        assert_eq!(data[16..20], 1u32.to_le_bytes());
        let units: Vec<u16> = data[HEADER_SIZE as usize..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), format!("{path}\0\0"));
    }
}
