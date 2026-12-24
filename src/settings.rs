//! The settings dialog, and the helpers it shares with the About window.

use crate::about;
use crate::colors;
use crate::editor;
use crate::hotspot;
use crate::options::{CORNERS, Corner, HOT_SECONDS, Options, SCROLL_SPEEDS, SYMBOL_SIZES};
use crate::win::{TITLE, error_box_over, instance, wide};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::Dialogs::{
    CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW,
};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "TravelerScreenSaver_Dialog";

const ID_OK: i32 = IDOK;
const ID_CANCEL: i32 = IDCANCEL;
const ID_ABOUT: i32 = 100;
const ID_SPEED: i32 = 101;
const ID_SPEED_LABEL: i32 = 102;
const ID_SIZE: i32 = 103;
const ID_SIZE_LABEL: i32 = 104;
const ID_COLOR: i32 = 106;
const ID_CORNER: i32 = 107;
const ID_WAIT: i32 = 108;
const ID_WAIT_LABEL: i32 = 109;
const ID_MESSAGES: i32 = 110;
const ID_SOUND: i32 = 111;
const ID_BLOCK: i32 = 112;
const ID_BUSY: i32 = 113;
const ID_BATTERY: i32 = 114;

// Trackbar messages, which windows-sys does not define.
const TBM_GETPOS: u32 = WM_USER;
const TBM_SETPOS: u32 = WM_USER + 5;
const TBM_SETRANGEMIN: u32 = WM_USER + 7;
const TBM_SETRANGEMAX: u32 = WM_USER + 8;
const TBM_SETTICFREQ: u32 = WM_USER + 20;

thread_local! {
    static FONT: RefCell<HFONT> = const { RefCell::new(null_mut()) };
    /// The glow color chosen so far, as ARGB.
    static COLOR: Cell<u32> = const { Cell::new(0) };
}

/// ARGB to the BGR that GDI uses.
fn colorref(argb: u32) -> u32 {
    (argb & 0xFF00) | ((argb & 0xFF) << 16) | ((argb >> 16) & 0xFF)
}

/// Lets the user pick the glow color, starting from the current one.
fn pick_color(dialog: HWND) {
    let current = COLOR.get();
    let mut custom = [0u32; 16];
    let mut choose = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: dialog,
        rgbResult: colorref(current),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    // SAFETY: `choose` and `custom`, which holds the 16 colors it expects, outlive the call.
    if unsafe { ChooseColorW(&mut choose) } != 0 {
        COLOR.set(0xFF00_0000 | colorref(choose.rgbResult));
        // SAFETY: A handle that is stale or null only makes the call fail.
        unsafe { InvalidateRect(GetDlgItem(dialog, ID_COLOR), null(), 0) };
    }
}

/// Paints the color button as a swatch of the chosen color.
///
/// # Safety
///
/// `lparam` must be the one Windows sent with `WM_DRAWITEM`.
unsafe fn draw_swatch(lparam: LPARAM) {
    // SAFETY: For `WM_DRAWITEM`, `lparam` points to a `DRAWITEMSTRUCT` that lasts through the call.
    unsafe {
        let item = &*(lparam as *const DRAWITEMSTRUCT);
        let mut area = item.rcItem;
        let sunk = item.itemState & ODS_SELECTED != 0;
        DrawEdge(
            item.hDC,
            &mut area,
            if sunk { EDGE_SUNKEN } else { EDGE_RAISED },
            BF_RECT | BF_ADJUST,
        );
        let brush = CreateSolidBrush(colorref(COLOR.get()));
        FillRect(item.hDC, &area, brush);
        DeleteObject(brush);
        if item.itemState & ODS_FOCUS != 0 {
            let mut focus = area;
            InflateRect(&mut focus, -scale(2), -scale(2));
            DrawFocusRect(item.hDC, &focus);
        }
    }
}

/// Scales a 96 DPI measurement to the system DPI.
pub(crate) fn scale(value: i32) -> i32 {
    // SAFETY: Takes no pointers.
    value * unsafe { GetDpiForSystem() } as i32 / 96
}

pub(crate) fn make_font(points: f32, weight: u32, italic: bool) -> HFONT {
    let face = wide("Segoe UI");
    // SAFETY: The strings are NUL terminated and outlive the call.
    unsafe {
        CreateFontW(
            -((points * GetDpiForSystem() as f32 / 72.0).round() as i32),
            0,
            0,
            0,
            weight as i32,
            u32::from(italic),
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        )
    }
}

pub(crate) fn child(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    id: i32,
    [x, y, width, height]: [i32; 4],
) -> HWND {
    let (class, text) = (wide(class), wide(text));
    // SAFETY: The strings are NUL terminated and outlive the call. The font lasts as long as the
    // controls that use it.
    unsafe {
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            scale(x),
            scale(y),
            scale(width),
            scale(height),
            parent,
            id as usize as HMENU,
            instance(),
            null(),
        );
        let font = FONT.with(|font| *font.borrow());
        SendMessageW(window, WM_SETFONT, font as WPARAM, 1);
        window
    }
}

/// A standard Windows push button.
fn button(parent: HWND, text: &str, style: u32, id: i32, bounds: [i32; 4]) {
    child(parent, "BUTTON", text, WS_TABSTOP | style, id, bounds);
}

fn trackbar(
    parent: HWND,
    id: i32,
    range: std::ops::RangeInclusive<i32>,
    tick: i32,
    value: i32,
    bounds: [i32; 4],
) -> HWND {
    let bar = child(
        parent,
        "msctls_trackbar32",
        "",
        WS_TABSTOP | TBS_AUTOTICKS,
        id,
        bounds,
    );
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe {
        SendMessageW(bar, TBM_SETRANGEMIN, 0, *range.start() as LPARAM);
        SendMessageW(bar, TBM_SETRANGEMAX, 1, *range.end() as LPARAM);
        SendMessageW(bar, TBM_SETTICFREQ, tick as WPARAM, 0);
        SendMessageW(bar, TBM_SETPOS, 1, value as LPARAM);
    }
    bar
}

fn combo(parent: HWND, id: i32, items: &[&str], selected: &str, bounds: [i32; 4]) -> HWND {
    let combo = child(
        parent,
        "COMBOBOX",
        "",
        WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        id,
        bounds,
    );
    for item in items {
        let text = wide(item);
        // SAFETY: The pointer in lparam is to a NUL terminated string that outlives the call, which
        // copies it.
        unsafe { SendMessageW(combo, CB_ADDSTRING, 0, text.as_ptr() as LPARAM) };
    }
    if let Some(index) = items.iter().position(|item| *item == selected) {
        // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
        // pointer.
        unsafe { SendMessageW(combo, CB_SETCURSEL, index, 0) };
    }
    combo
}

/// A check box, which is ticked if `on`.
fn checkbox(parent: HWND, text: &str, id: i32, bounds: [i32; 4], on: bool) -> HWND {
    let window = child(
        parent,
        "BUTTON",
        text,
        WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        id,
        bounds,
    );
    let check = if on { BST_CHECKED } else { BST_UNCHECKED };
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe { SendMessageW(window, BM_SETCHECK, check as WPARAM, 0) };
    window
}

fn is_checked(dialog: HWND, id: i32) -> bool {
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe { SendDlgItemMessageW(dialog, id, BM_GETCHECK, 0, 0) as u32 == BST_CHECKED }
}

fn tooltip(parent: HWND, control: HWND, text: &str) {
    let class = wide("tooltips_class32");
    let mut text = wide(text);
    // SAFETY: `info` and `text` outlive the calls, and the tooltip copies the text.
    unsafe {
        let tip = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            null(),
            WS_POPUP | TTS_ALWAYSTIP,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            instance(),
            null(),
        );
        let info = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: parent,
            uId: control as usize,
            lpszText: text.as_mut_ptr(),
            ..Default::default()
        };
        SendMessageW(tip, TTM_ADDTOOLW, 0, &info as *const _ as LPARAM);
    }
}

fn set_text(dialog: HWND, id: i32, text: &str) {
    let text = wide(text);
    // SAFETY: A handle that is stale or null only makes the call fail. The strings are NUL
    // terminated and outlive the call.
    unsafe { SetDlgItemTextW(dialog, id, text.as_ptr()) };
}

fn position(dialog: HWND, id: i32) -> i32 {
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe { SendDlgItemMessageW(dialog, id, TBM_GETPOS, 0, 0) as i32 }
}

fn selection(dialog: HWND, id: i32) -> usize {
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe { SendDlgItemMessageW(dialog, id, CB_GETCURSEL, 0, 0) as usize }
}

fn update_labels(dialog: HWND) {
    let speed = position(dialog, ID_SPEED);
    set_text(dialog, ID_SPEED_LABEL, &format!("Scroll Speed: {speed}"));
    let size = position(dialog, ID_SIZE);
    set_text(dialog, ID_SIZE_LABEL, &format!("Symbol Size: {size}"));
    let wait = position(dialog, ID_WAIT);
    set_text(
        dialog,
        ID_WAIT_LABEL,
        &format!("Corner Wait: {wait} seconds"),
    );
}

/// Creates a fixed size dialog, centered over its owner or the screen.
pub(crate) fn dialog(
    title: &str,
    owner: HWND,
    width: i32,
    height: i32,
    procedure: WNDPROC,
) -> HWND {
    // One class for each kind of dialog, as a class has one window procedure.
    let kind = procedure.map_or(0, |p| p as usize);
    let (class, title) = (wide(&format!("{CLASS}{kind:x}")), wide(title));
    let style = WS_CAPTION | WS_SYSMENU;
    // SAFETY: `registration`, the strings and the rectangles outlive the calls that use them, and
    // the procedure has the signature Windows expects.
    unsafe {
        let registration = WNDCLASSW {
            lpfnWndProc: procedure,
            hInstance: instance(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        // Fails harmlessly when the class is already registered.
        RegisterClassW(&registration);

        let mut frame = RECT {
            right: scale(width),
            bottom: scale(height),
            ..Default::default()
        };
        AdjustWindowRectEx(&mut frame, style, FALSE, 0);
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);

        let mut area = RECT {
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
            ..Default::default()
        };
        if !owner.is_null() {
            GetWindowRect(owner, &mut area);
        }
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            (area.left + area.right - width) / 2,
            (area.top + area.bottom - height) / 2,
            width,
            height,
            owner,
            null_mut(),
            instance(),
            null(),
        )
    }
}

/// For a dialog's `WM_NCDESTROY`. A dialog destroyed by a message that another
/// program sent leaves `run_dialog` waiting, so this gives it one to wake on.
///
/// # Safety
///
/// The arguments must be the ones Windows gave the dialog's procedure.
pub(crate) unsafe fn dialog_gone(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: The caller passes what Windows gave its window procedure.
    unsafe {
        PostMessageW(null_mut(), WM_NULL, 0, 0);
        DefWindowProcW(window, message, wparam, lparam)
    }
}

/// Handles messages until the dialog is destroyed.
pub(crate) fn run_dialog(window: HWND) {
    // SAFETY: `message` is a local, filled before it is used.
    unsafe {
        ShowWindow(window, SW_SHOW);
        let mut message = MSG::default();
        while IsWindow(window) != 0 && GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

pub fn show(options: &Options) {
    let controls = INITCOMMONCONTROLSEX {
        dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_BAR_CLASSES | ICC_LINK_CLASS | ICC_STANDARD_CLASSES,
    };
    // SAFETY: `controls` outlives the call.
    unsafe { InitCommonControlsEx(&controls) };
    FONT.with(|font| *font.borrow_mut() = make_font(9.75, FW_NORMAL, false));

    let title = format!("{TITLE} Settings");
    let window = dialog(&title, null_mut(), 304, 496, Some(settings_proc));

    child(window, "STATIC", "", 0, ID_SPEED_LABEL, [12, 9, 280, 23]);
    let speed = trackbar(
        window,
        ID_SPEED,
        SCROLL_SPEEDS,
        10,
        options.scroll_speed,
        [12, 33, 280, 45],
    );
    tooltip(window, speed, "How fast should the data stream by?");

    child(window, "STATIC", "", 0, ID_SIZE_LABEL, [12, 85, 280, 23]);
    let size = trackbar(
        window,
        ID_SIZE,
        SYMBOL_SIZES,
        5,
        options.symbol_size,
        [12, 109, 280, 45],
    );
    tooltip(window, size, "How big should the symbols be?");

    child(window, "STATIC", "Glow Color:", 0, -1, [12, 157, 280, 23]);
    COLOR.set(colors::argb(&options.glow_color));
    let color = child(
        window,
        "BUTTON",
        "",
        WS_TABSTOP | BS_OWNERDRAW as u32,
        ID_COLOR,
        [14, 181, 278, 28],
    );
    tooltip(window, color, "What color should we paint with?");

    let corners: Vec<&str> = CORNERS.iter().map(|&(name, _)| name).collect();
    child(window, "STATIC", "Hot Corner:", 0, -1, [12, 219, 136, 23]);
    let corner = combo(
        window,
        ID_CORNER,
        &corners,
        &options.hot_corner,
        [14, 245, 134, 200],
    );
    tooltip(
        window,
        corner,
        "Resting the mouse here starts the screen saver, without locking",
    );
    child(window, "STATIC", "Cold Corner:", 0, -1, [156, 219, 136, 23]);
    let block = combo(
        window,
        ID_BLOCK,
        &corners,
        &options.block_corner,
        [156, 245, 136, 200],
    );
    tooltip(
        window,
        block,
        "Resting the mouse here keeps Windows from starting the screen saver",
    );

    child(window, "STATIC", "", 0, ID_WAIT_LABEL, [12, 283, 280, 23]);
    let wait = trackbar(
        window,
        ID_WAIT,
        HOT_SECONDS,
        1,
        options.hot_seconds,
        [12, 307, 280, 45],
    );
    tooltip(
        window,
        wait,
        "How long should the mouse rest in the corner?",
    );

    let busy = checkbox(
        window,
        "Not while something is full screen",
        ID_BUSY,
        [12, 358, 280, 22],
        options.spare_busy,
    );
    tooltip(
        window,
        busy,
        "The hot corner waits while a program is full screen, a presentation is on, or Windows is holding notifications back",
    );
    let battery = checkbox(
        window,
        "Dim and slow down on battery",
        ID_BATTERY,
        [12, 382, 280, 22],
        options.battery_saver,
    );
    tooltip(
        window,
        battery,
        "Saves power while the computer is unplugged",
    );

    button(window, "Messages...", 0, ID_MESSAGES, [12, 412, 110, 28]);
    checkbox(
        window,
        "Play a sound",
        ID_SOUND,
        [136, 414, 156, 24],
        options.sound,
    );

    button(window, "About", 0, ID_ABOUT, [12, 454, 82, 28]);
    button(
        window,
        "OK",
        BS_DEFPUSHBUTTON as u32,
        ID_OK,
        [122, 454, 82, 28],
    );
    button(window, "Cancel", 0, ID_CANCEL, [210, 454, 82, 28]);

    update_labels(window);
    run_dialog(window);
}

/// Returns false when something could not be saved.
fn save(dialog: HWND) -> bool {
    let mut options = Options {
        scroll_speed: position(dialog, ID_SPEED),
        symbol_size: position(dialog, ID_SIZE),
        hot_seconds: position(dialog, ID_WAIT),
        ..Options::load()
    };
    options.glow_color = colors::hex(COLOR.get());
    options.sound = is_checked(dialog, ID_SOUND);
    options.spare_busy = is_checked(dialog, ID_BUSY);
    options.battery_saver = is_checked(dialog, ID_BATTERY);
    if let Some(&(name, _)) = CORNERS.get(selection(dialog, ID_CORNER)) {
        options.hot_corner = name.to_string();
    }
    if let Some(&(name, _)) = CORNERS.get(selection(dialog, ID_BLOCK)) {
        options.block_corner = name.to_string();
    }
    if options.corner() != Corner::Off && options.corner() == options.blocking_corner() {
        error_box_over(
            dialog,
            "The hot corner and the cold corner must be different.",
        );
        return false;
    }
    if let Err(error) = options.save().and_then(|()| hotspot::apply(&options)) {
        error_box_over(
            dialog,
            &format!("Failed to save the options!\nError: {error}"),
        );
        return false;
    }
    true
}

unsafe extern "system" fn settings_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // SAFETY: These are the arguments Windows passed to the window procedure.
        WM_NCDESTROY => return unsafe { dialog_gone(window, message, wparam, lparam) },
        WM_HSCROLL => update_labels(window),
        WM_DRAWITEM => {
            // SAFETY: These are the arguments Windows passed to the window procedure.
            unsafe { draw_swatch(lparam) };
            return 1;
        }
        WM_COMMAND => match i32::from(wparam as u16) {
            ID_OK => {
                if save(window) {
                    // SAFETY: A handle that is stale or null only makes the call fail.
                    unsafe { DestroyWindow(window) };
                }
            }
            // SAFETY: A handle that is stale or null only makes the call fail.
            ID_CANCEL => unsafe {
                DestroyWindow(window);
            },
            ID_COLOR => pick_color(window),
            ID_ABOUT => about::show(window),
            ID_MESSAGES => editor::show(window),
            _ => {}
        },
        // SAFETY: These are the arguments Windows passed to the window procedure.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}
