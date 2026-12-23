//! The settings and About dialogs, laid out like the C# forms.

use crate::colors::COLORS;
use crate::options::{FONT_FAMILY, FONT_SIZES, Options, SPEEDS};
use crate::win::{TITLE, error_box, instance, wide};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::{
    GdipCreateBitmapFromStream, GdipCreateHICONFromBitmap,
};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::{SHCreateMemStream, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

static OK_ICON: &[u8] = include_bytes!("../assets/ni0016-24.png");
static CANCEL_ICON: &[u8] = include_bytes!("../assets/ni0067-24.png");
static ABOUT_ICON: &[u8] = include_bytes!("../assets/nd0067-24.png");

const CLASS: &str = "CG_Traveler_Dialog";

const ID_OK: i32 = IDOK;
const ID_CANCEL: i32 = IDCANCEL;
const ID_ABOUT: i32 = 100;
const ID_SPEED: i32 = 101;
const ID_SPEED_LABEL: i32 = 102;
const ID_SIZE: i32 = 103;
const ID_SIZE_LABEL: i32 = 104;
const ID_FAMILY: i32 = 105;
const ID_COLOR: i32 = 106;

// Trackbar messages, which windows-sys does not define.
const TBM_GETPOS: u32 = WM_USER;
const TBM_SETPOS: u32 = WM_USER + 5;
const TBM_SETRANGEMIN: u32 = WM_USER + 7;
const TBM_SETRANGEMAX: u32 = WM_USER + 8;
const TBM_SETTICFREQ: u32 = WM_USER + 20;

thread_local! {
    static FONT: RefCell<HFONT> = const { RefCell::new(null_mut()) };
}

/// Scales a 96 DPI measurement to the system DPI.
fn scale(value: i32) -> i32 {
    value * unsafe { GetDpiForSystem() } as i32 / 96
}

fn make_font(points: f32, weight: u32, italic: bool) -> HFONT {
    let face = wide("Segoe UI");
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

fn child(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    id: i32,
    [x, y, width, height]: [i32; 4],
) -> HWND {
    let (class, text) = (wide(class), wide(text));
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

fn button(parent: HWND, text: &str, icon: &[u8], style: u32, id: i32, bounds: [i32; 4]) {
    let button = child(parent, "BUTTON", text, WS_TABSTOP | style, id, bounds);
    let mut bitmap = null_mut();
    let mut handle: HICON = null_mut();
    unsafe {
        let stream = SHCreateMemStream(icon.as_ptr(), icon.len() as u32);
        if !stream.is_null() && GdipCreateBitmapFromStream(stream, &mut bitmap) == 0 {
            GdipCreateHICONFromBitmap(bitmap, &mut handle);
            SendMessageW(button, BM_SETIMAGE, IMAGE_ICON as WPARAM, handle as LPARAM);
        }
    }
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
        unsafe { SendMessageW(combo, CB_ADDSTRING, 0, text.as_ptr() as LPARAM) };
    }
    if let Some(index) = items.iter().position(|item| *item == selected) {
        unsafe { SendMessageW(combo, CB_SETCURSEL, index, 0) };
    }
    combo
}

fn tooltip(parent: HWND, control: HWND, text: &str) {
    let class = wide("tooltips_class32");
    let mut text = wide(text);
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
    unsafe { SetDlgItemTextW(dialog, id, text.as_ptr()) };
}

fn position(dialog: HWND, id: i32) -> i32 {
    unsafe { SendDlgItemMessageW(dialog, id, TBM_GETPOS, 0, 0) as i32 }
}

fn selection(dialog: HWND, id: i32) -> usize {
    unsafe { SendDlgItemMessageW(dialog, id, CB_GETCURSEL, 0, 0) as usize }
}

fn thousands(value: i32) -> String {
    if value >= 1000 {
        format!("{},{:03}", value / 1000, value % 1000)
    } else {
        value.to_string()
    }
}

fn update_labels(dialog: HWND) {
    let speed = thousands(position(dialog, ID_SPEED));
    set_text(
        dialog,
        ID_SPEED_LABEL,
        &format!("Speed (milliseconds): {speed}"),
    );
    let size = position(dialog, ID_SIZE);
    set_text(dialog, ID_SIZE_LABEL, &format!("Font Size: {size}"));
}

/// Creates a fixed size dialog, centered over its owner or the screen.
fn dialog(title: &str, owner: HWND, width: i32, height: i32, procedure: WNDPROC) -> HWND {
    let (class, title) = (wide(&format!("{CLASS}{width}")), wide(title));
    let style = WS_CAPTION | WS_SYSMENU;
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

/// Handles messages until the dialog is destroyed.
fn run_dialog(window: HWND) {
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
    unsafe { InitCommonControlsEx(&controls) };
    FONT.with(|font| *font.borrow_mut() = make_font(9.75, FW_NORMAL, false));

    let title = format!("{TITLE} Settings");
    let window = dialog(&title, null_mut(), 304, 339, Some(settings_proc));

    child(window, "STATIC", "", 0, ID_SPEED_LABEL, [12, 9, 280, 23]);
    let speed = trackbar(
        window,
        ID_SPEED,
        SPEEDS,
        150,
        options.speed,
        [12, 33, 280, 45],
    );
    tooltip(window, speed, "How often should we update?");

    child(window, "STATIC", "", 0, ID_SIZE_LABEL, [12, 85, 280, 23]);
    let size = trackbar(
        window,
        ID_SIZE,
        FONT_SIZES,
        10,
        options.font_size,
        [12, 109, 280, 45],
    );
    tooltip(window, size, "How big should the font be?");

    child(window, "STATIC", "Font Family:", 0, -1, [12, 157, 280, 23]);
    let family = combo(
        window,
        ID_FAMILY,
        &[FONT_FAMILY],
        &options.font_family,
        [14, 183, 278, 200],
    );
    tooltip(window, family, "Which font should we use?");

    child(window, "STATIC", "Glow Color:", 0, -1, [12, 222, 280, 23]);
    let names: Vec<&str> = COLORS.iter().map(|&(name, _)| name).collect();
    let color = combo(
        window,
        ID_COLOR,
        &names,
        &options.glow_color,
        [14, 248, 278, 300],
    );
    tooltip(window, color, "What color should we paint with?");

    button(
        window,
        "Ok",
        OK_ICON,
        BS_DEFPUSHBUTTON as u32,
        ID_OK,
        [12, 288, 91, 38],
    );
    button(window, "About", ABOUT_ICON, 0, ID_ABOUT, [109, 288, 93, 38]);
    button(
        window,
        "Cancel",
        CANCEL_ICON,
        0,
        ID_CANCEL,
        [208, 289, 84, 37],
    );

    update_labels(window);
    run_dialog(window);
}

fn save(dialog: HWND) {
    let mut options = Options {
        speed: position(dialog, ID_SPEED),
        font_size: position(dialog, ID_SIZE),
        ..Options::load()
    };
    // The only font family offered.
    options.font_family = FONT_FAMILY.to_string();
    if let Some(&(name, _)) = COLORS.get(selection(dialog, ID_COLOR)) {
        options.glow_color = name.to_string();
    }
    if let Err(error) = options.save() {
        error_box(&format!("Failed to save the options!\nError: {error}"));
    }
}

unsafe extern "system" fn settings_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_HSCROLL => update_labels(window),
        WM_COMMAND => match i32::from(wparam as u16) {
            ID_OK => {
                save(window);
                unsafe { DestroyWindow(window) };
            }
            ID_CANCEL => unsafe {
                DestroyWindow(window);
            },
            ID_ABOUT => about(window),
            _ => {}
        },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

fn label_with_font(parent: HWND, text: &str, style: u32, font: HFONT, bounds: [i32; 4]) {
    let label = child(parent, "STATIC", text, style, -1, bounds);
    unsafe { SendMessageW(label, WM_SETFONT, font as WPARAM, 1) };
}

fn link(parent: HWND, url: &str, bounds: [i32; 4]) {
    child(
        parent,
        "SysLink",
        &format!("<a>{url}</a>"),
        WS_TABSTOP,
        -1,
        bounds,
    );
}

fn about(owner: HWND) {
    // Act as a modal dialog.
    unsafe { EnableWindow(owner, FALSE) };
    let window = dialog(&format!("About {TITLE}"), owner, 522, 317, Some(about_proc));

    const SS_CENTER: u32 = 1;
    let heading = make_font(15.25, FW_SEMIBOLD, false);
    label_with_font(window, TITLE, SS_CENTER, heading, [12, 18, 498, 35]);
    let italic = make_font(9.75, FW_NORMAL, true);
    let copyright = "Copyright (c) 2005 - 2021 by CodeGator. All rights reserved.";
    label_with_font(window, copyright, 0, italic, [12, 55, 498, 23]);

    child(window, "STATIC", "Traveler Font:", 0, -1, [12, 91, 90, 20]);
    link(
        window,
        "https://www.therpf.com/forums/threads/travelers-font.299039/",
        [104, 91, 410, 20],
    );
    let small = make_font(8.25, FW_NORMAL, true);
    let credit = "Traveler Font Copyright (c) 2019 by Mars Traveler. All rights reserved.";
    label_with_font(window, credit, 0, small, [12, 120, 463, 20]);
    child(window, "STATIC", "Code:", 0, -1, [12, 157, 90, 20]);
    link(
        window,
        "http://github.com/codegator/cg.traveler",
        [104, 157, 410, 20],
    );
    child(window, "STATIC", "CodeGator:", 0, -1, [12, 183, 90, 20]);
    link(window, "http://codegator.com", [104, 183, 410, 20]);
    child(
        window,
        "STATIC",
        ".NET Screen Saver:",
        0,
        -1,
        [12, 226, 122, 20],
    );
    link(
        window,
        "https://sites.harding.edu/fmccown/screensaver/screensaver.html",
        [135, 226, 385, 20],
    );

    button(
        window,
        "Ok",
        OK_ICON,
        BS_DEFPUSHBUTTON as u32,
        ID_OK,
        [218, 267, 89, 38],
    );
    run_dialog(window);

    unsafe {
        DeleteObject(heading);
        DeleteObject(italic);
        DeleteObject(small);
    }
}

fn close_about(window: HWND) {
    unsafe {
        // Re-enable the owner first so that it gets the focus back.
        let owner = GetWindow(window, GW_OWNER);
        EnableWindow(owner, TRUE);
        DestroyWindow(window);
    }
}

unsafe extern "system" fn about_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND if matches!(i32::from(wparam as u16), ID_OK | ID_CANCEL) => close_about(window),
        WM_CLOSE => close_about(window),
        WM_NOTIFY => unsafe {
            let header = &*(lparam as *const NMHDR);
            if header.code == NM_CLICK || header.code == NM_RETURN {
                let link = &*(lparam as *const NMLINK);
                // The link text is the address itself.
                let mut text = [0u16; 256];
                GetWindowTextW(link.hdr.hwndFrom, text.as_mut_ptr(), text.len() as i32);
                let text = String::from_utf16_lossy(&text);
                let url = text
                    .trim_end_matches('\0')
                    .trim_start_matches("<a>")
                    .trim_end_matches("</a>");
                let (verb, url) = (wide("open"), wide(url));
                ShellExecuteW(window, verb.as_ptr(), url.as_ptr(), null(), null(), SW_SHOW);
            }
        },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_thousands() {
        assert_eq!(thousands(500), "500");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(5000), "5,000");
    }
}
