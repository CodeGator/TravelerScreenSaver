//! Keeps CodeGator's screen savers from running on top of one another. Each has its own hot corner
//! watcher, and Windows does not count a saver that a watcher started, so the savers settle it
//! between themselves.

use crate::win::wide;
use std::ptr::null;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_GETSCREENSAVERRUNNING, SystemParametersInfoW,
};

/// Held by whichever saver is running. Every one of them must use this same name.
const NAME: &str = r"Local\CodeGator_ScreenSaverRunning";

/// The right to be on the screen, given up when dropped.
pub struct Turn {
    mutex: HANDLE,
    /// Whether Windows itself started this saver.
    by_windows: bool,
}

/// Whether Windows has started a screen saver.
fn windows_is_running_one() -> bool {
    let mut running = 0i32;
    // SAFETY: The pointer is to a local of the type the call fills.
    unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENSAVERRUNNING,
            0,
            (&mut running as *mut i32).cast(),
            0,
        );
    }
    running != 0
}

/// Claims the screen. None means that another saver has it, and this one should not start.
pub fn claim() -> Option<Turn> {
    claim_named(NAME, windows_is_running_one())
}

fn claim_named(name: &str, by_windows: bool) -> Option<Turn> {
    let name = wide(name);
    // SAFETY: The string is NUL terminated and outlives the call.
    let mutex = unsafe { CreateMutexW(null(), FALSE, name.as_ptr()) };
    // SAFETY: Takes no pointers.
    let taken = !mutex.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let turn = Turn { mutex, by_windows };
    // The one Windows starts always runs, since it may be what locks the computer.
    (!taken || by_windows).then_some(turn)
}

impl Turn {
    /// Whether Windows has since started a saver of its own, which this one should make way for.
    pub fn overtaken(&self) -> bool {
        !self.by_windows && windows_is_running_one()
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if !self.mutex.is_null() {
            // SAFETY: The handle is our own, and is not used again.
            unsafe { CloseHandle(self.mutex) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_at_a_time_unless_windows_asks() {
        let name = format!(r"Local\CodeGator_Test_{}", std::process::id());
        let first = claim_named(&name, false);
        assert!(first.is_some());
        assert!(claim_named(&name, false).is_none());
        assert!(claim_named(&name, true).is_some());
        drop(first);
        assert!(claim_named(&name, false).is_some());
    }
}
