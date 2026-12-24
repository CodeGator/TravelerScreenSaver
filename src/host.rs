//! What the computer is doing right now.

use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// Whether the computer is running on its battery.
pub fn on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` is a local for the call to fill.
    let known = unsafe { GetSystemPowerStatus(&mut status) } != 0;
    // 0 is unplugged, 1 plugged in, and 255 unknown, which is no reason to dim.
    known && status.ACLineStatus == 0
}
