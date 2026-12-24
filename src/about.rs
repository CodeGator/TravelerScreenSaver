//! The About window, patterned on the one in CodeGator's other open source
//! projects: Application, Contributors, License and Open Source tabs.
//!
//! The contributors come from CONTRIBUTORS.md, the license from LICENSE and
//! the list of components from build.rs, so none of it is typed in here.

use crate::settings::{child, dialog, dialog_gone, make_font, run_dialog, scale};
use crate::win::{TITLE, wide};
use serde::Deserialize;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const NAME: &str = "TravelerScreenSaver";
const REPOSITORY: &str = "github.com/CodeGator/TravelerScreenSaver";
const TAGLINE: &str = "A Travelers-inspired screen saver for Windows.";
const COPYRIGHT: &str = "\u{a9} 2020-2026 by CodeGator.";
const FONT_CREDIT: &str = "Traveler font \u{a9} 2019 by Mars Traveler. All rights reserved.";
const CONTRIBUTORS: &str = include_str!("../CONTRIBUTORS.md");
const LICENSE: &str = include_str!("../LICENSE");
const COMPONENTS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/licenses.json.z"));
static ICON: &[u8] = include_bytes!("../assets/codegator.png");

const TABS: [&str; 4] = ["APPLICATION", "CONTRIBUTORS", "LICENSE", "OPEN SOURCE"];
const ID_TAB: i32 = 200;
const ID_FILTER: i32 = 210;
const ID_LIST: i32 = 211;
const ID_NAME: i32 = 212;
const ID_LINK: i32 = 213;
const ID_DESCRIPTION: i32 = 214;
const ID_TERMS: i32 = 215;
const ID_TEXT: i32 = 216;
const ID_PRODUCT: i32 = 217;
const ID_WEAK: i32 = 218;
const ID_LICENSE: i32 = 219;

const WIDTH: i32 = 540;
const HEIGHT: i32 = 500;

// Colors, as 0x00BBGGRR.
const STRONG: u32 = 0x00101010;
const WEAK: u32 = 0x00666666;
const ACCENT: u32 = 0x00BF6A00;

// Styles and messages that windows-sys does not define.
const SS_CENTER: u32 = 0x1;
const SS_BITMAP: u32 = 0xE;
const SS_NOPREFIX: u32 = 0x80;
const STM_SETIMAGE: u32 = 0x172;
const EM_SETCUEBANNER: u32 = 0x1501;

#[derive(Deserialize)]
struct Component {
    name: String,
    version: String,
    description: String,
    license: String,
    link: String,
    text: usize,
}

#[derive(Deserialize, Default)]
struct Components {
    components: Vec<Component>,
    texts: Vec<String>,
}

/// The open source components, read from what build.rs stored.
fn components() -> Components {
    use std::io::Read;
    let mut json = String::new();
    let mut decoder = flate2::read::DeflateDecoder::new(COMPONENTS);
    if decoder.read_to_string(&mut json).is_err() {
        return Components::default();
    }
    serde_json::from_str(&json).unwrap_or_default()
}

/// Someone credited: the name shown, where it leads, and what they did.
#[derive(Debug, PartialEq)]
struct Credit<'a> {
    shown: &'a str,
    url: Option<&'a str>,
    role: &'a str,
}

/// "[text](url)" as its text and address.
fn markdown_link(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix('[')?.strip_suffix(')')?.split_once("](")
}

/// One line of the list. A handle, where there is one, is shown in place of
/// the name.
fn credit(line: &str) -> Option<Credit<'_>> {
    let (name, rest) = line.strip_prefix("- **")?.split_once("**")?;
    let (mut shown, mut url) = match markdown_link(name) {
        Some((name, url)) => (name, Some(url)),
        None => (name, None),
    };
    // A line may end at the name, with no word of what they did.
    let (who, role) = rest.split_once(": ").unwrap_or((rest, ""));
    if let Some(handle) = who.strip_prefix(" (") {
        let (handle, address) = handle
            .strip_prefix('[')?
            .strip_suffix("))")?
            .split_once("](")?;
        (shown, url) = (handle, Some(address));
    } else if !who.is_empty() {
        return None;
    }
    Some(Credit {
        shown,
        url,
        role: role.trim(),
    })
}

/// The groups of the list, each with its heading and the people in it.
fn credits(text: &str) -> Vec<(&str, Vec<Credit<'_>>)> {
    let mut groups: Vec<(&str, Vec<Credit>)> = Vec::new();
    let mut comment = false;
    for line in text.lines().map(str::trim_end) {
        comment |= line.starts_with("<!--");
        if comment {
            comment = !line.ends_with("-->");
        } else if let Some(heading) = line.strip_prefix("## ") {
            groups.push((heading, Vec::new()));
        } else if let (Some(who), Some(group)) = (credit(line), groups.last_mut()) {
            group.1.push(who);
        }
    }
    groups
}

struct State {
    data: Components,
    /// Every control that belongs to one tab, with the tab's number.
    pages: RefCell<Vec<(usize, HWND)>>,
    tab: Cell<usize>,
    /// The components listed, after filtering.
    shown: RefCell<Vec<usize>>,
    heading: HFONT,
    product: HFONT,
    strong: HFONT,
    small: HFONT,
    /// The picture control shows it, but does not own it.
    icon: Cell<HBITMAP>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn state() -> Option<Rc<State>> {
    STATE.with(|state| state.borrow().clone())
}

fn set_font(control: HWND, font: HFONT) {
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe { SendMessageW(control, WM_SETFONT, font as WPARAM, 1) };
}

fn set_window_text(control: HWND, text: &str) {
    let text = wide(text);
    // SAFETY: A handle that is stale or null only makes the call fail. The strings are NUL
    // terminated and outlive the call.
    unsafe { SetWindowTextW(control, text.as_ptr()) };
}

/// Edit controls want Windows line endings.
fn windows_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn link_markup(url: &str, text: &str) -> String {
    format!("<a href=\"{url}\">{text}</a>")
}

/// A read only box of text that scrolls.
fn text_box(parent: HWND, id: i32, text: &str, bounds: [i32; 4]) -> HWND {
    let style = WS_VSCROLL | WS_BORDER | WS_TABSTOP | (ES_MULTILINE | ES_READONLY) as u32;
    child(parent, "EDIT", &windows_lines(text), style, id, bounds)
}

/// How wide text is in a control's own font, in pixels.
fn text_width(control: HWND, text: &str) -> i32 {
    let text: Vec<u16> = text.encode_utf16().collect();
    let mut size = SIZE::default();
    // SAFETY: The device context is released before returning, the font put back first, and the
    // pointers are to locals with the length given.
    unsafe {
        let context = GetDC(control);
        let font = SendMessageW(control, WM_GETFONT, 0, 0) as HGDIOBJ;
        let previous = SelectObject(context, font);
        GetTextExtentPoint32W(context, text.as_ptr(), text.len() as i32, &mut size);
        SelectObject(context, previous);
        ReleaseDC(control, context);
    }
    size.cx
}

/// Joins the lines of each paragraph, so that the box can wrap them itself.
fn paragraphs(text: &str) -> String {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(|p| p.trim().replace('\n', " "))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The icon, scaled and laid over the dialog's background.
fn icon(size: i32) -> Option<HBITMAP> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(ICON))
        .read_info()
        .ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    if frame.color_type != png::ColorType::Rgba || frame.bit_depth != png::BitDepth::Eight {
        return None;
    }
    let (width, height) = (frame.width as usize, frame.height as usize);
    // SAFETY: Takes no pointers.
    let back = unsafe { GetSysColor(COLOR_BTNFACE) };
    let back = [back & 0xFF, (back >> 8) & 0xFF, (back >> 16) & 0xFF];

    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size,
        // Negative means that the top row comes first.
        biHeight: -size,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        ..Default::default()
    };
    let mut bits = null_mut();
    let bitmap =
        // SAFETY: `info` outlives the call, and `bits` receives the address of the new section.
        unsafe { CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
    if bitmap.is_null() {
        return None;
    }
    let size = size as usize;
    // SAFETY: the section holds size by size pixels of four bytes.
    let target = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), size * size * 4) };
    for (i, out) in target.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        // The average of the source pixels that land on this one.
        let span = |at: usize, length: usize| {
            let start = at * length / size;
            start..((at + 1) * length / size).max(start + 1)
        };
        let (mut sum, mut count) = ([0u32; 3], 0);
        for y in span(i / size, height) {
            for x in span(i % size, width) {
                let p = &pixels[(y * width + x) * 4..][..4];
                let alpha = u32::from(p[3]);
                for c in 0..3 {
                    sum[c] += (u32::from(p[c]) * alpha + back[c] * (255 - alpha)) / 255;
                }
                count += 1;
            }
        }
        let [r, g, b] = sum.map(|s| (s / count) as u8);
        *out = [b, g, r, 0];
    }
    Some(bitmap)
}

fn application_page(window: HWND, state: &State, add: &impl Fn(usize, HWND)) {
    let centered = SS_CENTER | SS_NOPREFIX;
    let picture = child(
        window,
        "STATIC",
        "",
        SS_BITMAP,
        -1,
        [(WIDTH - 84) / 2, 62, 84, 84],
    );
    if let Some(bitmap) = icon(scale(84)) {
        state.icon.set(bitmap);
        // SAFETY: The bitmap was just made and lasts until after the dialog is destroyed.
        unsafe {
            SendMessageW(
                picture,
                STM_SETIMAGE,
                IMAGE_BITMAP as WPARAM,
                bitmap as LPARAM,
            )
        };
    }
    add(0, picture);

    let name = child(
        window,
        "STATIC",
        NAME,
        centered,
        ID_PRODUCT,
        [0, 154, WIDTH, 56],
    );
    set_font(name, state.product);
    add(0, name);
    let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
    add(
        0,
        child(
            window,
            "STATIC",
            &version,
            centered,
            ID_WEAK,
            [0, 212, WIDTH, 20],
        ),
    );

    let url = format!("https://{REPOSITORY}");
    let shown = format!("{REPOSITORY} \u{2197}");
    let link = child(
        window,
        "SysLink",
        &link_markup(&url, &shown),
        WS_TABSTOP,
        -1,
        [0, 236, WIDTH, 22],
    );
    // A link control cannot center its text, so center the control.
    let width = text_width(link, &shown) + scale(2);
    let left = (scale(WIDTH) - width) / 2;
    // SAFETY: A handle that is stale or null only makes the call fail.
    unsafe { MoveWindow(link, left, scale(236), width, scale(22), TRUE) };
    add(0, link);

    add(
        0,
        child(window, "STATIC", TAGLINE, centered, -1, [0, 280, WIDTH, 20]),
    );
    let credit = child(
        window,
        "STATIC",
        FONT_CREDIT,
        centered,
        ID_WEAK,
        [0, 398, WIDTH, 18],
    );
    set_font(credit, state.small);
    add(0, credit);
    add(
        0,
        child(
            window,
            "STATIC",
            COPYRIGHT,
            centered,
            ID_WEAK,
            [0, 420, WIDTH, 20],
        ),
    );
}

fn contributors_page(window: HWND, state: &State, add: &impl Fn(usize, HWND)) {
    let thanks = format!("Thank you to everyone who has helped to make {NAME}.");
    add(
        1,
        child(window, "STATIC", &thanks, 0, -1, [16, 58, 508, 20]),
    );
    let mut y = 94;
    for (heading, people) in credits(CONTRIBUTORS) {
        let title = child(
            window,
            "STATIC",
            &heading.to_uppercase(),
            SS_NOPREFIX,
            -1,
            [16, y, 508, 20],
        );
        set_font(title, state.strong);
        add(1, title);
        y += 26;
        for who in people {
            let name = match who.url {
                Some(url) => child(
                    window,
                    "SysLink",
                    &link_markup(url, who.shown),
                    WS_TABSTOP,
                    -1,
                    [28, y, 170, 22],
                ),
                None => child(
                    window,
                    "STATIC",
                    who.shown,
                    SS_NOPREFIX,
                    -1,
                    [28, y, 170, 22],
                ),
            };
            add(1, name);
            let role = child(
                window,
                "STATIC",
                who.role,
                SS_NOPREFIX,
                ID_WEAK,
                [210, y, 314, 22],
            );
            add(1, role);
            y += 24;
        }
        y += 14;
    }
}

fn open_source_page(window: HWND, state: &State, add: &impl Fn(usize, HWND)) {
    let caption = format!("{NAME} is built using these components:");
    add(
        3,
        child(window, "STATIC", &caption, 0, ID_WEAK, [12, 48, 516, 18]),
    );
    let filter = child(
        window,
        "EDIT",
        "",
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        ID_FILTER,
        [12, 70, 516, 24],
    );
    let cue = wide("Find a component");
    // SAFETY: The pointer in lparam is to a NUL terminated string that outlives the call, which
    // copies it.
    unsafe { SendMessageW(filter, EM_SETCUEBANNER, 1, cue.as_ptr() as LPARAM) };
    add(3, filter);
    let style = WS_BORDER | WS_VSCROLL | WS_TABSTOP | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32;
    add(
        3,
        child(window, "LISTBOX", "", style, ID_LIST, [12, 102, 180, 348]),
    );
    let name = child(
        window,
        "STATIC",
        "",
        SS_NOPREFIX,
        ID_NAME,
        [204, 102, 324, 26],
    );
    set_font(name, state.heading);
    add(3, name);
    add(
        3,
        child(
            window,
            "SysLink",
            "",
            WS_TABSTOP,
            ID_LINK,
            [204, 130, 324, 20],
        ),
    );
    add(
        3,
        child(
            window,
            "STATIC",
            "",
            SS_NOPREFIX,
            ID_DESCRIPTION,
            [204, 154, 324, 36],
        ),
    );
    add(
        3,
        child(
            window,
            "STATIC",
            "",
            SS_NOPREFIX,
            ID_TERMS,
            [204, 194, 324, 20],
        ),
    );
    add(3, text_box(window, ID_TEXT, "", [204, 218, 324, 232]));
}

/// Shows the component chosen in the list.
fn show_component(window: HWND) {
    let Some(state) = state() else { return };
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    let chosen = unsafe { SendDlgItemMessageW(window, ID_LIST, LB_GETCURSEL, 0, 0) };
    let component = state
        .shown
        .borrow()
        .get(chosen as usize)
        .and_then(|&i| state.data.components.get(i));
    let text = |id: i32, value: &str| {
        // SAFETY: A handle that is stale or null only makes the call fail.
        set_window_text(unsafe { GetDlgItem(window, id) }, value);
    };
    let Some(c) = component else {
        for id in [ID_NAME, ID_LINK, ID_DESCRIPTION, ID_TERMS, ID_TEXT] {
            text(id, "");
        }
        return;
    };
    text(ID_NAME, &format!("{}  {}", c.name, c.version));
    // These come from other people's packages, so only web addresses.
    let web = c.link.starts_with("https://") || c.link.starts_with("http://");
    let link = if web && !c.link.contains(['"', '<', '>']) {
        link_markup(&c.link, &c.link)
    } else {
        String::new()
    };
    text(ID_LINK, &link);
    text(ID_DESCRIPTION, &c.description);
    let terms = if c.license.is_empty() {
        "see below"
    } else {
        &c.license
    };
    text(ID_TERMS, &format!("License: {terms}"));
    let full = state.data.texts.get(c.text).map_or("", String::as_str);
    text(ID_TEXT, &windows_lines(full));
}

/// Fills the list with the components that match the filter.
fn fill_list(window: HWND) {
    let Some(state) = state() else { return };
    let mut typed = [0u16; 128];
    let length =
        // SAFETY: The buffer is a local, and its true length is given.
        unsafe { GetDlgItemTextW(window, ID_FILTER, typed.as_mut_ptr(), typed.len() as i32) };
    let needle = String::from_utf16_lossy(&typed[..length as usize])
        .trim()
        .to_lowercase();
    let shown: Vec<usize> = (0..state.data.components.len())
        .filter(|&i| {
            let c = &state.data.components[i];
            c.name.to_lowercase().contains(&needle) || c.license.to_lowercase().contains(&needle)
        })
        .collect();
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe { SendDlgItemMessageW(window, ID_LIST, LB_RESETCONTENT, 0, 0) };
    for &i in &shown {
        let c = &state.data.components[i];
        let label = wide(&format!("{}  {}", c.name, c.version));
        // SAFETY: The pointer in lparam is to a NUL terminated string that outlives the call, which
        // copies it.
        unsafe {
            SendDlgItemMessageW(window, ID_LIST, LB_ADDSTRING, 0, label.as_ptr() as LPARAM);
        }
    }
    *state.shown.borrow_mut() = shown;
    // SAFETY: A handle that is stale or null only makes the call fail. The message carries no
    // pointer.
    unsafe { SendDlgItemMessageW(window, ID_LIST, LB_SETCURSEL, 0, 0) };
    show_component(window);
}

fn show_tab(window: HWND, tab: usize) {
    let Some(state) = state() else { return };
    state.tab.set(tab);
    for &(page, control) in state.pages.borrow().iter() {
        // SAFETY: A handle that is stale or null only makes the call fail.
        unsafe { ShowWindow(control, if page == tab { SW_SHOW } else { SW_HIDE }) };
    }
    for i in 0..TABS.len() {
        // SAFETY: A handle that is stale or null only makes the call fail. No rectangle means all
        // of the window.
        unsafe { InvalidateRect(GetDlgItem(window, ID_TAB + i as i32), null(), TRUE) };
    }
}

/// Tabs are plain words, the chosen one dark and underlined.
fn draw_tab(item: &DRAWITEMSTRUCT) {
    let Some(state) = state() else { return };
    let tab = (item.CtlID as i32 - ID_TAB) as usize;
    let Some(label) = TABS.get(tab) else { return };
    let chosen = state.tab.get() == tab;
    let mut area = item.rcItem;
    let text = wide(label);
    // SAFETY: The device context and rectangle come with the draw message; `text` and `line` are
    // locals, and the brush made here is deleted here.
    unsafe {
        FillRect(item.hDC, &area, GetSysColorBrush(COLOR_BTNFACE));
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, if chosen { STRONG } else { WEAK });
        SelectObject(item.hDC, state.strong);
        DrawTextW(
            item.hDC,
            text.as_ptr(),
            -1,
            &mut area,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if chosen {
            let line = RECT {
                top: area.bottom - scale(3),
                left: area.left + scale(16),
                right: area.right - scale(16),
                ..area
            };
            let brush = CreateSolidBrush(ACCENT);
            FillRect(item.hDC, &line, brush);
            DeleteObject(brush);
        }
        // Only once the keyboard is in use.
        if item.itemState & ODS_FOCUS != 0 && item.itemState & ODS_NOFOCUSRECT == 0 {
            DrawFocusRect(item.hDC, &item.rcItem);
        }
    }
}

/// Shows the About window over the settings dialog, until it is closed.
pub fn show(owner: HWND) {
    let shared = Rc::new(State {
        data: components(),
        pages: RefCell::new(Vec::new()),
        tab: Cell::new(0),
        shown: RefCell::new(Vec::new()),
        heading: make_font(13.0, FW_SEMIBOLD, false),
        product: make_font(28.0, FW_BOLD, false),
        strong: make_font(10.5, FW_SEMIBOLD, false),
        small: make_font(8.25, FW_NORMAL, true),
        icon: Cell::new(null_mut()),
    });
    STATE.with(|state| *state.borrow_mut() = Some(shared.clone()));

    // Act as a modal dialog.
    // SAFETY: A handle that is stale or null only makes the call fail.
    unsafe { EnableWindow(owner, FALSE) };
    let title = format!("About {TITLE}");
    let window = dialog(&title, owner, WIDTH, HEIGHT, Some(about_proc));

    for (i, name) in TABS.iter().enumerate() {
        let style = WS_TABSTOP | BS_OWNERDRAW as u32;
        let left = 8 + i as i32 * 131;
        child(
            window,
            "BUTTON",
            name,
            style,
            ID_TAB + i as i32,
            [left, 8, 131, 32],
        );
    }
    let add = |tab: usize, control: HWND| shared.pages.borrow_mut().push((tab, control));
    application_page(window, &shared, &add);
    contributors_page(window, &shared, &add);
    let license = paragraphs(LICENSE);
    add(
        2,
        text_box(window, ID_LICENSE, &license, [12, 50, 516, 400]),
    );
    open_source_page(window, &shared, &add);
    child(
        window,
        "BUTTON",
        "OK",
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        IDOK,
        [446, 460, 82, 28],
    );
    fill_list(window);
    show_tab(window, 0);
    run_dialog(window);

    STATE.with(|state| *state.borrow_mut() = None);
    // SAFETY: The dialog is gone, so nothing still uses these; deleting a null handle does nothing.
    unsafe {
        let fonts = [shared.heading, shared.product, shared.strong, shared.small];
        for object in fonts.into_iter().chain([shared.icon.get()]) {
            DeleteObject(object);
        }
    }
}

fn close(window: HWND) {
    // SAFETY: A handle that is stale or null only makes the call fail.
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
    let id = i32::from(wparam as u16);
    let code = (wparam >> 16) as u32;
    match message {
        // SAFETY: These are the arguments Windows passed to the window procedure.
        WM_NCDESTROY => return unsafe { dialog_gone(window, message, wparam, lparam) },
        WM_CLOSE => close(window),
        WM_COMMAND if id == IDOK || id == IDCANCEL => close(window),
        WM_COMMAND if (ID_TAB..ID_TAB + TABS.len() as i32).contains(&id) => {
            show_tab(window, (id - ID_TAB) as usize);
        }
        WM_COMMAND if id == ID_FILTER && code == EN_CHANGE => fill_list(window),
        WM_COMMAND if id == ID_LIST && code == LBN_SELCHANGE => show_component(window),
        WM_DRAWITEM => {
            // SAFETY: WM_DRAWITEM carries a pointer to a DRAWITEMSTRUCT that lasts while the
            // message is handled.
            draw_tab(unsafe { &*(lparam as *const DRAWITEMSTRUCT) });
            return 1;
        }
        // SAFETY: WM_CTLCOLORSTATIC carries a device context and a control, and the calls take no
        // other pointers.
        WM_CTLCOLORSTATIC => unsafe {
            let (context, control) = (wparam as HDC, lparam as HWND);
            let id = GetDlgCtrlID(control);
            // Read only text boxes ask here too; keep them white.
            if id == ID_TEXT || id == ID_LICENSE {
                SetBkColor(context, GetSysColor(COLOR_WINDOW));
                return GetSysColorBrush(COLOR_WINDOW) as LRESULT;
            }
            SetBkMode(context, TRANSPARENT as i32);
            SetTextColor(
                context,
                match id {
                    ID_PRODUCT => ACCENT,
                    ID_WEAK => WEAK,
                    _ => STRONG,
                },
            );
            return GetSysColorBrush(COLOR_BTNFACE) as LRESULT;
        },
        // SAFETY: WM_NOTIFY carries a pointer to an NMHDR that lasts while the message is handled.
        // NM_CLICK and NM_RETURN come only from the links here, which send an NMLINK, and its
        // address is NUL terminated.
        WM_NOTIFY => unsafe {
            let header = &*(lparam as *const NMHDR);
            if header.code == NM_CLICK || header.code == NM_RETURN {
                let link = &*(lparam as *const NMLINK);
                let verb = wide("open");
                let url = &link.item.szUrl;
                ShellExecuteW(window, verb.as_ptr(), url.as_ptr(), null(), null(), SW_SHOW);
            }
        },
        // SAFETY: These are the arguments Windows passed to the window procedure.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_contributor_line_is_read() {
        let groups = credits(CONTRIBUTORS);
        let after = CONTRIBUTORS.split("-->").last().unwrap();
        let listed = after.lines().filter(|l| l.starts_with('-')).count();
        assert_eq!(groups.iter().map(|g| g.1.len()).sum::<usize>(), listed);
        assert_eq!(
            groups[0].1[0],
            Credit {
                shown: "@martycook",
                url: Some("https://github.com/martycook"),
                role: "",
            }
        );
    }

    #[test]
    fn the_components_are_built_in() {
        let data = components();
        let wgpu = data.components.iter().find(|c| c.name == "wgpu").unwrap();
        assert!(wgpu.license.contains("MIT"));
        for c in &data.components {
            assert!(!data.texts[c.text].trim().is_empty(), "{}", c.name);
        }
        assert!(LICENSE.starts_with("MIT License"));
        assert!(icon(84).is_some());
    }
}
