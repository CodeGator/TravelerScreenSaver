//! The Messages window, where the messages from the future are written.

use crate::messages::{self, Level, Text};
use crate::settings::{child, dialog, dialog_gone, run_dialog};
use crate::win::{error_box_over, wide};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const WIDTH: i32 = 560;
const HEIGHT: i32 = 500;

const ID_LIST: i32 = 200;
const ID_KIND: i32 = 201;
const ID_WORDS: i32 = 202;
const ID_NOTE: i32 = 203;
const ID_NEW: i32 = 204;
const ID_DELETE: i32 = 205;
const ID_REMOVE_OWN: i32 = 206;

// An edit control message, which windows-sys does not define here.
const EM_SETLIMITTEXT: u32 = 0x00C5;

const KINDS: [(&str, Level); 3] = [
    ("Message", Level::Message),
    ("Alert", Level::Alert),
    ("Critical", Level::Critical),
];

thread_local! {
    /// The messages as they stand in the window.
    static TEXTS: RefCell<Vec<Text>> = const { RefCell::new(Vec::new()) };
    static CHANGED: Cell<bool> = const { Cell::new(false) };
    /// Set while the window fills its own controls, which report that as a
    /// change.
    static FILLING: Cell<bool> = const { Cell::new(false) };
    /// How many of the messages, from the top, come with the screen saver. Those are always sent,
    /// and cannot be changed here. The user's own come after them.
    static BUILT_IN: Cell<usize> = const { Cell::new(0) };
}

fn item(window: HWND, id: i32) -> HWND {
    // SAFETY: A handle that is stale or null only makes the call fail.
    unsafe { GetDlgItem(window, id) }
}

fn send(window: HWND, id: i32, message: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: A handle that is stale or null only makes the call fail. Callers that pass a pointer
    // in lparam keep what it points to alive.
    unsafe { SendDlgItemMessageW(window, id, message, wparam, lparam) }
}

fn set_text(window: HWND, id: i32, text: &str) {
    let text = wide(text);
    // SAFETY: A handle that is stale or null only makes the call fail. The strings are NUL
    // terminated and outlive the call.
    unsafe { SetDlgItemTextW(window, id, text.as_ptr()) };
}

/// The message chosen in the list.
fn chosen(window: HWND) -> Option<usize> {
    usize::try_from(send(window, ID_LIST, LB_GETCURSEL, 0, 0)).ok()
}

/// One line of the list.
fn row(text: &Text) -> Vec<u16> {
    let kind = KINDS
        .iter()
        .find(|&&(_, level)| level == text.level)
        .map_or("", |&(name, _)| name);
    wide(&format!("{kind}\t{}", text.words.replace('|', " ")))
}

/// Lists the messages again, choosing one of them.
fn fill_list(window: HWND, choose: Option<usize>) {
    let rows: Vec<Vec<u16>> = TEXTS.with(|texts| texts.borrow().iter().map(row).collect());
    send(window, ID_LIST, LB_RESETCONTENT, 0, 0);
    for row in &rows {
        send(window, ID_LIST, LB_ADDSTRING, 0, row.as_ptr() as isize);
    }
    if let Some(index) = choose.filter(|&i| i < rows.len()) {
        send(window, ID_LIST, LB_SETCURSEL, index, 0);
    }
    fill_editor(window);
}

/// Shows the chosen message below the list.
fn fill_editor(window: HWND) {
    let text = chosen(window).and_then(|i| TEXTS.with(|texts| texts.borrow().get(i).cloned()));
    FILLING.set(true);
    let kind = text
        .as_ref()
        .and_then(|t| KINDS.iter().position(|&(_, level)| level == t.level));
    send(window, ID_KIND, CB_SETCURSEL, kind.unwrap_or(usize::MAX), 0);
    let words = text
        .as_ref()
        .map_or_else(String::new, |t| t.words.replace('|', "\r\n"));
    set_text(window, ID_WORDS, &words);
    FILLING.set(false);
    let fixed = chosen(window).is_some_and(|i| i < BUILT_IN.get());
    for id in [ID_KIND, ID_WORDS, ID_DELETE] {
        // SAFETY: A handle that is stale or null only makes the call fail.
        unsafe { EnableWindow(item(window, id), i32::from(text.is_some() && !fixed)) };
    }
    note(window, text.as_ref(), fixed);
}

/// Warns when a message cannot be shown as written.
fn note(window: HWND, text: Option<&Text>, built_in: bool) {
    let note = match text {
        Some(_) if built_in => "This one comes with the screen saver, so it cannot be changed.",
        Some(text) if !messages::fits(&text.words) => {
            "Too long: the end of this message will be cut off."
        }
        Some(text) if !messages::drawable(&text.words) => {
            "Some characters cannot be drawn and will show as ?."
        }
        _ => "",
    };
    set_text(window, ID_NOTE, note);
}

/// Takes what has been typed into the chosen message.
fn take_edit(window: HWND) {
    if FILLING.get() {
        return;
    }
    let Some(index) = chosen(window) else {
        return;
    };
    // A message from the file can be longer than the box lets one be typed.
    let edit = item(window, ID_WORDS);
    // SAFETY: A handle that is stale or null only makes the call fail.
    let size = unsafe { GetWindowTextLengthW(edit) }.max(0) + 1;
    let mut buffer = vec![0u16; size as usize];
    // SAFETY: The buffer holds `size` characters.
    let length = unsafe { GetWindowTextW(edit, buffer.as_mut_ptr(), size) };
    let words = String::from_utf16_lossy(&buffer[..length as usize])
        .replace('\r', "")
        .replace('\n', "|");
    let kind = send(window, ID_KIND, CB_GETCURSEL, 0, 0);
    let text = TEXTS.with(|texts| {
        let mut texts = texts.borrow_mut();
        let text = texts.get_mut(index)?;
        text.words = words;
        if let Some(&(_, level)) = usize::try_from(kind).ok().and_then(|k| KINDS.get(k)) {
            text.level = level;
        }
        Some(text.clone())
    });
    let Some(text) = text else {
        return;
    };
    CHANGED.set(true);
    // Rewrite its line of the list in place.
    let row = row(&text);
    send(window, ID_LIST, LB_DELETESTRING, index, 0);
    send(
        window,
        ID_LIST,
        LB_INSERTSTRING,
        index,
        row.as_ptr() as isize,
    );
    send(window, ID_LIST, LB_SETCURSEL, index, 0);
    note(window, Some(&text), false);
}

fn add(window: HWND) {
    let last = TEXTS.with(|texts| {
        let mut texts = texts.borrow_mut();
        texts.push(Text {
            level: Level::Message,
            words: String::new(),
        });
        texts.len() - 1
    });
    CHANGED.set(true);
    fill_list(window, Some(last));
    // SAFETY: A handle that is stale or null only makes the call fail.
    unsafe { SetFocus(item(window, ID_WORDS)) };
}

fn delete(window: HWND) {
    let Some(index) = chosen(window) else {
        return;
    };
    let left = TEXTS.with(|texts| {
        let mut texts = texts.borrow_mut();
        // Never one that comes with the screen saver.
        if (BUILT_IN.get()..texts.len()).contains(&index) {
            texts.remove(index);
        }
        texts.len()
    });
    CHANGED.set(true);
    fill_list(window, left.checked_sub(1).map(|last| index.min(last)));
}

fn confirm(window: HWND, question: &str) -> bool {
    let (question, title) = (wide(question), wide("Messages"));
    let style = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2;
    // SAFETY: The strings are NUL terminated and outlive the call.
    unsafe { MessageBoxW(window, question.as_ptr(), title.as_ptr(), style) == IDYES }
}

fn remove_own(window: HWND) {
    if confirm(window, "Remove all of your own messages?") {
        TEXTS.with(|texts| texts.borrow_mut().truncate(BUILT_IN.get()));
        CHANGED.set(true);
        fill_list(window, Some(0));
    }
}

fn close(window: HWND) {
    // SAFETY: A handle that is stale or null only makes the call fail.
    unsafe {
        // Before destroying, so that the owner is what gets the focus.
        EnableWindow(GetWindow(window, GW_OWNER), TRUE);
        DestroyWindow(window);
    }
}

fn save(window: HWND) {
    // Leave the file as it is, comments and all.
    if !CHANGED.get() {
        return close(window);
    }
    // The built in messages are not kept, as they always come with the screen saver.
    let own = TEXTS.with(|texts| {
        texts
            .borrow()
            .iter()
            .skip(BUILT_IN.get())
            .cloned()
            .collect::<Vec<_>>()
    });
    match messages::save(&own) {
        Ok(()) => close(window),
        Err(error) => error_box_over(
            window,
            &format!("Failed to save the messages!\nError: {error}"),
        ),
    }
}

fn cancel(window: HWND) {
    if !CHANGED.get() || confirm(window, "Discard your changes?") {
        close(window);
    }
}

/// Shows the Messages window over the settings dialog, until it is closed.
pub fn show(owner: HWND) {
    let loaded = match messages::load_to_edit() {
        Ok(texts) => texts,
        Err(error) => {
            return error_box_over(
                owner,
                &format!("Failed to read your messages!\nError: {error}"),
            );
        }
    };
    let mut all = messages::built_in();
    BUILT_IN.set(all.len());
    all.extend(loaded);
    TEXTS.with(|texts| *texts.borrow_mut() = all);
    CHANGED.set(false);

    // Act as a modal dialog.
    // SAFETY: A handle that is stale or null only makes the call fail.
    unsafe { EnableWindow(owner, FALSE) };
    let window = dialog("Messages", owner, WIDTH, HEIGHT, Some(editor_proc));

    let style = WS_TABSTOP
        | WS_BORDER
        | WS_VSCROLL
        | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT | LBS_USETABSTOPS) as u32;
    child(window, "LISTBOX", "", style, ID_LIST, [12, 12, 536, 230]);
    // Where the words start, in dialog units.
    let stop = 48i32;
    send(window, ID_LIST, LB_SETTABSTOPS, 1, &raw const stop as isize);

    child(window, "STATIC", "Kind:", 0, -1, [12, 254, 40, 22]);
    let style = WS_TABSTOP | CBS_DROPDOWNLIST as u32;
    child(window, "COMBOBOX", "", style, ID_KIND, [56, 250, 140, 200]);
    for (name, _) in KINDS {
        let name = wide(name);
        send(window, ID_KIND, CB_ADDSTRING, 0, name.as_ptr() as isize);
    }
    child(
        window,
        "STATIC",
        "Press Enter to start a new line.",
        0,
        -1,
        [210, 254, 338, 22],
    );
    let style = WS_TABSTOP
        | WS_BORDER
        | WS_VSCROLL
        | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32;
    child(window, "EDIT", "", style, ID_WORDS, [12, 282, 536, 110]);
    send(window, ID_WORDS, EM_SETLIMITTEXT, 500, 0);
    child(
        window,
        "STATIC",
        "{ID}, {LAT}, {LON} and {ELEVATION} become new random numbers each time.",
        0,
        -1,
        [12, 400, 536, 22],
    );
    child(window, "STATIC", "", 0, ID_NOTE, [12, 424, 536, 22]);

    for (name, id, bounds) in [
        ("New", ID_NEW, [12, 460, 82, 28]),
        ("Delete", ID_DELETE, [102, 460, 82, 28]),
        ("Remove Mine", ID_REMOVE_OWN, [192, 460, 124, 28]),
        ("OK", IDOK, [376, 460, 82, 28]),
        ("Cancel", IDCANCEL, [466, 460, 82, 28]),
    ] {
        child(window, "BUTTON", name, WS_TABSTOP, id, bounds);
    }

    fill_list(window, Some(0));
    // SAFETY: A handle that is stale or null only makes the call fail.
    unsafe { SetFocus(item(window, ID_LIST)) };
    run_dialog(window);
}

unsafe extern "system" fn editor_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND => {
            let notice = (wparam >> 16) as u32;
            match i32::from(wparam as u16) {
                ID_LIST if notice == LBN_SELCHANGE => fill_editor(window),
                ID_KIND if notice == CBN_SELCHANGE => take_edit(window),
                ID_WORDS if notice == EN_CHANGE => take_edit(window),
                ID_NEW => add(window),
                ID_DELETE => delete(window),
                ID_REMOVE_OWN => remove_own(window),
                IDOK => save(window),
                IDCANCEL => cancel(window),
                _ => {}
            }
        }
        // SAFETY: These are the arguments Windows passed to the window procedure.
        WM_NCDESTROY => return unsafe { dialog_gone(window, message, wparam, lparam) },
        WM_CLOSE => cancel(window),
        // SAFETY: These are the arguments Windows passed to the window procedure.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}
