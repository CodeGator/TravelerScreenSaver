//! Versions up to 0.1 could watch a corner of the desktop, from a program that the user's Run key
//! started at sign in. That is gone, and this takes away what it left behind.

use crate::win::wide;
use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyValueW};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "TravelerScreenSaver";

/// Removes the entry that started the watcher at sign in, if there is one.
pub fn forget() -> std::io::Result<()> {
    let (key, name) = (wide(RUN_KEY), wide(RUN_VALUE));
    // SAFETY: The strings are NUL terminated and outlive the call.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        0 | ERROR_FILE_NOT_FOUND => Ok(()),
        status => Err(std::io::Error::from_raw_os_error(status as i32)),
    }
}
