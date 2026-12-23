//! Carries over what was set in 0.2.0, when the program was called
//! CG_Traveler.

use crate::hotspot;
use crate::messages;
use crate::options::{self, Options};
use crate::win::wide;
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

const OLD_NAME: &str = "CG_Traveler";
const OLD_KEY: &str = r"SOFTWARE\CodeGator\CG_Traveler";

/// Does nothing once everything has moved.
pub fn carry_over() {
    settings();
    // A failure leaves the old list where it is, to be tried again.
    let _ = messages::carry_over(OLD_NAME);
    startup_entry();
}

fn settings() {
    if Options::stored(options::KEY).is_some() {
        return;
    }
    if let Some(old) = Options::stored(OLD_KEY)
        && old.save().is_ok()
    {
        // A watcher from 0.2.0 that is still running reads this, and ends
        // when it is gone.
        let key = wide(OLD_KEY);
        // SAFETY: The strings are NUL terminated and outlive the call.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, key.as_ptr()) };
    }
}

/// The old entry that starts the watcher at sign in names a file that the
/// upgrade removed.
fn startup_entry() {
    let (key, name) = (wide(hotspot::RUN_KEY), wide(OLD_NAME));
    // SAFETY: The strings are NUL terminated and outlive the call. No pointer to receive data is
    // given, so none is written.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    } == 0;
    if found && hotspot::apply(&Options::load()).is_ok() {
        // SAFETY: The strings are NUL terminated and outlive the call.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
    }
}
