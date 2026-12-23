//! Small helpers shared by the Windows code.

use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const TITLE: &str = concat!("TravelerScreenSaver ", env!("CARGO_PKG_VERSION"));

/// Converts to the NUL terminated UTF-16 that Windows expects.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn instance() -> HINSTANCE {
    // SAFETY: A null name asks for this program, and is always valid.
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

pub fn error_box(message: &str) {
    error_box_over(null_mut(), message);
}

/// An error box that holds up the window it is about, if there is one.
pub fn error_box_over(owner: HWND, message: &str) {
    let (message, title) = (wide(message), wide(TITLE));
    // SAFETY: The strings are NUL terminated and outlive the call.
    unsafe {
        MessageBoxW(
            owner,
            message.as_ptr(),
            title.as_ptr(),
            // In front of anything, a full screen saver included.
            MB_OK | MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND,
        );
    }
}
