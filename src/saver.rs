//! The screen saver windows: one per monitor, or one inside the preview box.

use crate::effect::{Layer, Rng, blank_layer, tick};
use crate::options::Options;
use crate::render::{Graphics, Renderer};
use crate::win::{error_box, instance, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "CG_Traveler";

struct State {
    renderer: Renderer,
    back: Layer,
    front: Layer,
    rng: Rng,
    preview: bool,
    mouse: Option<(i32, i32)>,
}

impl State {
    fn new(options: &Options, width: i32, height: i32, preview: bool) -> Result<Self, String> {
        let renderer = Renderer::new(options, width, height)?;
        let layer = blank_layer(renderer.line_count(), renderer.line_length);
        Ok(Self {
            back: layer.clone(),
            front: layer,
            renderer,
            rng: Rng::new(),
            preview,
            mouse: None,
        })
    }

    fn advance(&mut self) {
        tick(&mut self.back, &mut self.rng);
        tick(&mut self.front, &mut self.rng);
    }

    /// Draws off screen first, then copies to the window, to avoid flicker.
    unsafe fn paint(&self, window: HWND) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(window, &mut paint);
            let mut client = RECT::default();
            GetClientRect(window, &mut client);

            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
            let previous = SelectObject(memory, bitmap);

            if let Ok(graphics) = Graphics::from_hdc(memory) {
                // A failed frame is skipped; the next tick tries again.
                let _ = self.renderer.paint(&graphics, &self.back, &self.front);
            }
            BitBlt(
                screen,
                0,
                0,
                client.right,
                client.bottom,
                memory,
                0,
                0,
                SRCCOPY,
            );

            SelectObject(memory, previous);
            DeleteObject(bitmap);
            DeleteDC(memory);
            EndPaint(window, &paint);
        }
    }
}

/// Runs full screen on every monitor until the user touches something.
pub fn run(options: &Options) -> Result<(), String> {
    register()?;
    let mut monitors: Vec<RECT> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_monitor),
            &mut monitors as *mut _ as LPARAM,
        );
    }
    for bounds in monitors {
        let window = create(options, WS_EX_TOPMOST, WS_POPUP, bounds, null_mut(), false)?;
        unsafe {
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
        }
    }
    message_loop();
    Ok(())
}

/// Draws inside the preview box of the Windows screen saver dialog.
pub fn preview(options: &Options, parent: HWND) -> Result<(), String> {
    register()?;
    let mut bounds = RECT::default();
    if unsafe { GetClientRect(parent, &mut bounds) } == 0 {
        return Err("The preview window could not be found.".to_string());
    }
    create(options, 0, WS_CHILD | WS_VISIBLE, bounds, parent, true)?;
    message_loop();
    Ok(())
}

unsafe extern "system" fn collect_monitor(
    _: HMONITOR,
    _: HDC,
    bounds: *mut RECT,
    data: LPARAM,
) -> windows_sys::core::BOOL {
    unsafe { (*(data as *mut Vec<RECT>)).push(*bounds) };
    TRUE
}

fn register() -> Result<(), String> {
    let name = wide(CLASS);
    let class = WNDCLASSW {
        lpfnWndProc: Some(window_proc),
        hInstance: instance(),
        lpszClassName: name.as_ptr(),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&class) } == 0 {
        return Err("The window class could not be registered.".to_string());
    }
    Ok(())
}

fn create(
    options: &Options,
    extended_style: u32,
    style: u32,
    bounds: RECT,
    parent: HWND,
    preview: bool,
) -> Result<HWND, String> {
    let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
    let state = Box::new(State::new(options, width, height, preview)?);
    let class = wide(CLASS);
    let window = unsafe {
        CreateWindowExW(
            extended_style,
            class.as_ptr(),
            class.as_ptr(),
            style,
            bounds.left,
            bounds.top,
            width,
            height,
            parent,
            null_mut(),
            instance(),
            null(),
        )
    };
    if window.is_null() {
        return Err("The window could not be created.".to_string());
    }
    // The window owns the state from here until WM_NCDESTROY.
    unsafe {
        SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(state) as isize);
        SetTimer(window, 1, options.speed as u32, None);
    }
    Ok(window)
}

fn message_loop() {
    unsafe {
        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut State;
        if state.is_null() {
            return DefWindowProcW(window, message, wparam, lparam);
        }
        let preview = (*state).preview;

        match message {
            WM_TIMER => {
                (*state).advance();
                InvalidateRect(window, null(), FALSE);
            }
            WM_PAINT => (*state).paint(window),
            WM_ERASEBKGND => return 1,
            WM_SETCURSOR if !preview => {
                SetCursor(null_mut());
                return 1;
            }
            WM_MOUSEMOVE if !preview => {
                let x = i32::from(lparam as i16);
                let y = i32::from((lparam >> 16) as i16);
                // Ignore tiny movements, such as a bumped desk.
                if let Some((last_x, last_y)) = (*state).mouse
                    && ((last_x - x).abs() > 5 || (last_y - y).abs() > 5)
                {
                    PostQuitMessage(0);
                }
                (*state).mouse = Some((x, y));
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_CHAR if !preview => {
                PostQuitMessage(0);
            }
            WM_DESTROY => PostQuitMessage(0),
            WM_NCDESTROY => {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(state));
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        }
        0
    }
}

pub fn report(result: Result<(), String>) {
    if let Err(message) = result {
        error_box(&format!(
            "Failed to show the screen saver!\nError: {message}"
        ));
    }
}
