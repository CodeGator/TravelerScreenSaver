//! The hot corner: a small background process that starts the screen saver
//! when the mouse rests in the chosen corner of the desktop.
//!
//! It runs only while a corner is chosen, and is started at sign in by the
//! user's own Run key.

use crate::options::{Corner, Options};
use crate::win::wide;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, SetThreadExecutionState,
};
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Shell::{
    QUERY_USER_NOTIFICATION_STATE, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME,
    QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "TravelerScreenSaver";
/// How close to the corner counts, in pixels.
const REACH: i32 = 10;
const POLL: Duration = Duration::from_millis(200);

/// Decides when the mouse has rested long enough.
#[derive(Default)]
pub struct Dwell {
    since: Option<Instant>,
    /// Set after firing, until the mouse leaves the corner.
    spent: bool,
}

impl Dwell {
    /// For a watcher that has just started: a mouse already in the corner,
    /// as it often is at sign in, must leave and come back before it counts.
    pub fn starting() -> Self {
        Self {
            since: None,
            spent: true,
        }
    }

    pub fn update(&mut self, inside: bool, now: Instant, needed: Duration) -> bool {
        if !inside {
            *self = Self::default();
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let fire = !self.spent && now.duration_since(since) >= needed;
        self.spent |= fire;
        fire
    }
}

fn contains(screen: &RECT, x: i32, y: i32) -> bool {
    (screen.left..screen.right).contains(&x) && (screen.top..screen.bottom).contains(&y)
}

/// Whether a point is in the chosen corner of the whole desktop. With several
/// monitors, only corners that stick out count, not those where one monitor
/// leads on to another.
pub fn in_corner(corner: Corner, screens: &[RECT], x: i32, y: i32) -> bool {
    let (right, bottom) = match corner {
        Corner::Off => return false,
        Corner::TopLeft => (false, false),
        Corner::TopRight => (true, false),
        Corner::BottomLeft => (false, true),
        Corner::BottomRight => (true, true),
    };
    screens.iter().any(|screen| {
        let edge_x = if right { screen.right - 1 } else { screen.left };
        let edge_y = if bottom {
            screen.bottom - 1
        } else {
            screen.top
        };
        let beyond_x = edge_x + if right { 1 } else { -1 };
        let beyond_y = edge_y + if bottom { 1 } else { -1 };
        let open = |px, py| !screens.iter().any(|s| contains(s, px, py));
        contains(screen, x, y)
            && (x - edge_x).abs() < REACH
            && (y - edge_y).abs() < REACH
            && open(beyond_x, edge_y)
            && open(edge_x, beyond_y)
    })
}

unsafe extern "system" fn collect(
    _: HMONITOR,
    _: HDC,
    bounds: *mut RECT,
    data: LPARAM,
) -> windows_sys::core::BOOL {
    // SAFETY: `data` is the vector that `waiting_in` lent to EnumDisplayMonitors, which calls this
    // before it returns, and `bounds` is valid for the call.
    unsafe { (*(data as *mut Vec<RECT>)).push(*bounds) };
    TRUE
}

/// Whether the mouse is in a corner of the desktop.
fn mouse_in(corner: Corner) -> bool {
    let mut point = POINT::default();
    let mut screens: Vec<RECT> = Vec::new();
    // SAFETY: Every pointer is to a local of the type the call fills, and the vector outlives the
    // enumeration that fills it.
    unsafe {
        // Fails while the computer is locked.
        if GetCursorPos(&mut point) == 0 {
            return false;
        }
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect),
            &mut screens as *mut _ as LPARAM,
        );
    }
    in_corner(corner, &screens, point.x, point.y)
}

/// Whether nothing is in the way of starting the screen saver: it is not already running, nothing
/// is being dragged, and, if `spare_busy`, nothing is full screen or being presented.
fn free_to_start(spare_busy: bool) -> bool {
    let mut running = 0i32;
    // SAFETY: Every pointer is to a local of the type the call fills.
    unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENSAVERRUNNING,
            0,
            (&mut running as *mut i32).cast(),
            0,
        );
        // Not while something is being dragged.
        let held = [1, 2, 4].iter().any(|&button| GetAsyncKeyState(button) < 0);
        running == 0 && !held && !(spare_busy && busy())
    }
}

/// Whether a program is full screen, a presentation is on, or Windows is holding notifications back.
fn busy() -> bool {
    let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
    // SAFETY: `state` is a local for the call to fill.
    let status = unsafe { SHQueryUserNotificationState(&mut state) };
    status >= 0
        && matches!(
            state,
            QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE | QUNS_QUIET_TIME
        )
}

/// Keeps Windows from starting the screen saver or turning the display off, or stops doing so.
fn keep_awake(on: bool) {
    let flags = if on {
        ES_CONTINUOUS | ES_DISPLAY_REQUIRED
    } else {
        ES_CONTINUOUS
    };
    // SAFETY: Takes flags and no pointers. It lasts as long as this thread, or until changed.
    unsafe { SetThreadExecutionState(flags) };
}

/// Watches the mouse until no corner is in use.
pub fn watch() {
    let name = wide(r"Local\TravelerScreenSaver_HotCorner");
    // Held until the process ends, so that only one watches.
    // SAFETY: The strings are NUL terminated and outlive the call.
    let mutex = unsafe { CreateMutexW(null(), FALSE, name.as_ptr()) };
    // SAFETY: Takes no pointers.
    if mutex.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return;
    }
    // Tells Windows that this has started, to drop the busy pointer.
    let mut message = MSG::default();
    // SAFETY: `message` is a local for the call to fill.
    unsafe { PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) };

    let mut options = Options::load();
    let mut read = Instant::now();
    let mut dwell = Dwell::starting();
    let mut kept = false;
    loop {
        if read.elapsed() >= Duration::from_secs(2) {
            options = Options::load();
            read = Instant::now();
        }
        let (start, block) = (options.corner(), options.blocking_corner());
        if start == Corner::Off && block == Corner::Off {
            keep_awake(false);
            return;
        }
        // While the mouse rests in the blocking corner, Windows does not start the screen saver.
        let blocking = block != Corner::Off && block != start && mouse_in(block);
        if blocking != kept {
            keep_awake(blocking);
            kept = blocking;
        }
        let needed = Duration::from_secs(options.hot_seconds as u64);
        let waiting = start != Corner::Off && mouse_in(start) && free_to_start(options.spare_busy);
        if dwell.update(waiting, Instant::now(), needed)
            && let Ok(program) = std::env::current_exe()
            && let Ok(mut saver) = std::process::Command::new(program).arg("/s").spawn()
        {
            // Nothing to watch for until it has gone.
            let _ = saver.wait();
        }
        std::thread::sleep(POLL);
    }
}

/// Removes the entry that starts the watcher at sign in, if there is one.
pub fn forget() -> std::io::Result<()> {
    let (key, name) = (wide(RUN_KEY), wide(RUN_VALUE));
    // SAFETY: The strings are NUL terminated and outlive the call.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
        0 | ERROR_FILE_NOT_FOUND => Ok(()),
        status => Err(std::io::Error::from_raw_os_error(status as i32)),
    }
}

/// Starts or stops watching to suit the settings, now and at each sign in.
pub fn apply(options: &Options) -> std::io::Result<()> {
    if options.corner() == Corner::Off && options.blocking_corner() == Corner::Off {
        // A watcher that is running notices the setting and ends.
        return forget();
    }
    let program = std::env::current_exe()?;
    let (key, name) = (wide(RUN_KEY), wide(RUN_VALUE));
    let command = wide(&format!("\"{}\" /w", program.display()));
    // SAFETY: The strings are NUL terminated, and the size is that of `command` in bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            command.as_ptr().cast(),
            size_of_val(command.as_slice()) as u32,
        )
    };
    if status != 0 {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    std::process::Command::new(program).arg("/w").spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn finds_the_outer_corners_of_stacked_monitors() {
        let screens = [screen(0, 0, 3440, 1440), screen(0, -1440, 3440, 0)];
        assert!(in_corner(Corner::TopLeft, &screens, 2, -1438));
        // Where one monitor leads on to the other.
        assert!(!in_corner(Corner::TopLeft, &screens, 0, 0));
        assert!(!in_corner(Corner::BottomLeft, &screens, 0, -1));
        assert!(in_corner(Corner::BottomLeft, &screens, 0, 1439));
        assert!(in_corner(Corner::TopRight, &screens, 3439, -1440));
        assert!(in_corner(Corner::BottomRight, &screens, 3435, 1435));
        assert!(!in_corner(Corner::BottomRight, &screens, 3400, 1435));
        assert!(!in_corner(Corner::Off, &screens, 0, 1439));
    }

    #[test]
    fn fires_once_per_visit() {
        let start = Instant::now();
        let after = |s| start + Duration::from_secs(s);
        let needed = Duration::from_secs(3);
        let mut dwell = Dwell::default();
        assert!(!dwell.update(true, start, needed));
        assert!(!dwell.update(true, after(2), needed));
        assert!(dwell.update(true, after(3), needed));
        assert!(!dwell.update(true, after(60), needed));
        assert!(!dwell.update(false, after(61), needed));
        assert!(!dwell.update(true, after(62), needed));
        assert!(dwell.update(true, after(65), needed));
    }

    #[test]
    fn a_mouse_already_in_the_corner_must_leave_first() {
        let start = Instant::now();
        let after = |s| start + Duration::from_secs(s);
        let needed = Duration::from_secs(3);
        let mut dwell = Dwell::starting();
        assert!(!dwell.update(true, start, needed));
        assert!(!dwell.update(true, after(10), needed));
        assert!(!dwell.update(false, after(11), needed));
        assert!(!dwell.update(true, after(12), needed));
        assert!(dwell.update(true, after(15), needed));
    }
}
