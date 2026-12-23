//! Small helpers shared by the Windows code.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::HINSTANCE;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const TITLE: &str = concat!("TravelerScreenSaver ", env!("CARGO_PKG_VERSION"));

/// Converts to the NUL terminated UTF-16 that Windows expects.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

pub fn error_box(message: &str) {
    let (message, title) = (wide(message), wide(TITLE));
    unsafe {
        MessageBoxW(
            null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
