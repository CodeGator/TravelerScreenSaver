//! The screen saver windows: one per monitor, or one inside the preview box.

use crate::capture;
use crate::colors;
use crate::dissolve;
use crate::glitch;
use crate::gpu::{FORMAT, Gpu, Picture, Scene};
use crate::messages::{self, Schedule};
use crate::options::Options;
use crate::win::{error_box, instance, wide};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
};
use std::num::NonZeroIsize;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "TravelerScreenSaver";
/// Mouse movement, in pixels, that is taken to be on purpose.
const NUDGE: i32 = 8;

/// Set once the user has asked for the screen back.
static STOP: AtomicBool = AtomicBool::new(false);

/// One window and what is drawn in it.
struct Display {
    window: HWND,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    scene: Scene,
}

impl Display {
    fn new(
        gpu: &Gpu,
        options: &Options,
        window: HWND,
        desktop: Option<&Picture>,
        index: usize,
    ) -> Result<Self, String> {
        let mut client = RECT::default();
        unsafe { GetClientRect(window, &mut client) };
        let size = (client.right.max(1) as u32, client.bottom.max(1) as u32);

        let mut handle = Win32WindowHandle::new(
            NonZeroIsize::new(window as isize).ok_or("There is no window.")?,
        );
        handle.hinstance = NonZeroIsize::new(instance() as isize);
        // SAFETY: the windows outlive their surfaces; `play` drops the
        // displays before it returns and nothing destroys them earlier.
        let surface = unsafe {
            gpu.instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(
                        RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
                    ),
                    raw_window_handle: RawWindowHandle::Win32(handle),
                })
        }
        .map_err(|e| format!("The window cannot be drawn on: {e}"))?;

        let mut config = surface
            .get_default_config(&gpu.adapter, size.0, size.1)
            .ok_or("The graphics adapter cannot draw to this window.")?;
        config.format = FORMAT;
        // Waiting on one screen's refresh is enough to pace them all.
        config.present_mode = if index == 0 {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        surface.configure(&gpu.device, &config);

        let color = colors::argb(&options.glow_color);
        let seed = Instant::now().elapsed().as_nanos() as u64 + clock_seed() + index as u64;
        let scene = Scene::new(gpu, options, color, size, desktop, seed);
        Ok(Self {
            window,
            surface,
            config,
            scene,
        })
    }

    /// Returns false when there was nothing to draw on.
    fn draw(&mut self, gpu: &Gpu, seconds: f64, progress: f32, collapse: Option<f32>) -> bool {
        use wgpu::CurrentSurfaceTexture::*;
        match self.surface.get_current_texture() {
            Success(frame) | Suboptimal(frame) => {
                let view = frame.texture.create_view(&Default::default());
                self.scene.draw(gpu, &view, seconds, progress, collapse);
                gpu.queue.present(frame);
                true
            }
            Outdated | Lost => {
                self.surface.configure(&gpu.device, &self.config);
                false
            }
            _ => false,
        }
    }
}

fn clock_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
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
    // Look at the desktop before anything covers it.
    let pictures: Vec<_> = monitors.iter().map(|&m| capture::desktop(m)).collect();
    let gpu = Gpu::new()?;

    let mut displays = Vec::new();
    for (index, (&bounds, picture)) in monitors.iter().zip(&pictures).enumerate() {
        let window = create(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            WS_POPUP,
            bounds,
            null_mut(),
        )?;
        let mut display = Display::new(&gpu, options, window, picture.as_ref(), index)?;
        // Messages appear on the primary monitor only.
        if bounds.left == 0 && bounds.top == 0 {
            let schedule = Schedule::new(messages::load(), clock_seed());
            display.scene.carry_messages(schedule);
        }
        displays.push(display);
    }
    for display in &displays {
        unsafe { ShowWindow(display.window, SW_SHOW) };
    }
    if let Some(display) = displays.first() {
        take_focus(display.window);
    }
    play(&gpu, displays, dissolve::SECONDS);
    Ok(())
}

/// Brings a window to the front and gives it the keyboard. Windows refuses
/// this to a program started in the background, unless it first shares input
/// with the program in front.
fn take_focus(window: HWND) {
    unsafe {
        let front = GetWindowThreadProcessId(GetForegroundWindow(), null_mut());
        let own = GetCurrentThreadId();
        let shared = front != 0 && front != own && AttachThreadInput(own, front, TRUE) != 0;
        SetForegroundWindow(window);
        SetFocus(window);
        if shared {
            AttachThreadInput(own, front, FALSE);
        }
    }
}

/// Draws inside the preview box of the Windows screen saver dialog.
pub fn preview(options: &Options, parent: HWND) -> Result<(), String> {
    register()?;
    let mut bounds = RECT::default();
    if unsafe { GetClientRect(parent, &mut bounds) } == 0 {
        return Err("The preview window could not be found.".to_string());
    }
    let gpu = Gpu::new()?;
    let window = create(0, WS_CHILD | WS_VISIBLE, bounds, parent)?;
    // Marks the window as one that ignores input.
    unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, 1) };
    let display = Display::new(&gpu, options, window, None, 0)?;
    play(&gpu, vec![display], 0.0);
    Ok(())
}

/// Animates until asked to quit.
fn play(gpu: &Gpu, mut displays: Vec<Display>, opening: f64) {
    let started = Instant::now();
    let mut stopping: Option<Instant> = None;
    let mut message = MSG::default();
    // Keys already down when this started, such as the one that started it.
    let mut held = keys_down();
    let interactive = displays
        .first()
        .is_some_and(|d| unsafe { GetWindowLongPtrW(d.window, GWLP_USERDATA) } == 0);
    'running: loop {
        unsafe {
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    break 'running;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        // The preview box can vanish along with the dialog that held it.
        if displays.iter().any(|d| unsafe { IsWindow(d.window) } == 0) {
            break;
        }

        let seconds = started.elapsed().as_secs_f64();
        let progress = if opening > 0.0 {
            (seconds / opening).min(1.0) as f32
        } else {
            1.0
        };
        // A key press counts even if another program has the keyboard.
        let down = keys_down();
        if interactive && down.iter().zip(&held).any(|(&now, &before)| now && !before) {
            STOP.store(true, Ordering::Relaxed);
        }
        held = down;
        if stopping.is_none() && STOP.load(Ordering::Relaxed) {
            stopping = Some(Instant::now());
        }
        let collapse = stopping.map(|since| {
            (since.elapsed().as_secs_f64() / glitch::COLLAPSE_SECONDS).min(1.0) as f32
        });
        let mut drawn = false;
        for display in &mut displays {
            drawn |= display.draw(gpu, seconds, progress, collapse);
        }
        if collapse.is_some_and(|c| c >= 1.0) {
            break;
        }
        if !drawn {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // Give the desktop back before spending any time cleaning up.
    for display in &displays {
        unsafe { ShowWindow(display.window, SW_HIDE) };
    }
}

/// Which keys and mouse buttons are down.
fn keys_down() -> [bool; 255] {
    std::array::from_fn(|key| key > 0 && unsafe { GetAsyncKeyState(key as i32) } < 0)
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

fn create(extended_style: u32, style: u32, bounds: RECT, parent: HWND) -> Result<HWND, String> {
    let class = wide(CLASS);
    let window = unsafe {
        CreateWindowExW(
            extended_style,
            class.as_ptr(),
            class.as_ptr(),
            style,
            bounds.left,
            bounds.top,
            bounds.right - bounds.left,
            bounds.bottom - bounds.top,
            parent,
            null_mut(),
            instance(),
            null(),
        )
    };
    if window.is_null() {
        return Err("The window could not be created.".to_string());
    }
    Ok(window)
}

/// Where the mouse was when it was first seen.
static MOUSE: std::sync::Mutex<Option<(i32, i32)>> = std::sync::Mutex::new(None);

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let preview = GetWindowLongPtrW(window, GWLP_USERDATA) != 0;
        match message {
            // Leave whatever is there until the first frame is drawn.
            WM_ERASEBKGND => return 1,
            WM_PAINT => {
                ValidateRect(window, null());
            }
            WM_SETCURSOR if !preview => {
                SetCursor(null_mut());
                return 1;
            }
            WM_MOUSEMOVE if !preview => {
                let mut point = POINT::default();
                GetCursorPos(&mut point);
                let mut first = MOUSE.lock().unwrap_or_else(|e| e.into_inner());
                let (x, y) = *first.get_or_insert((point.x, point.y));
                if (x - point.x).abs() > NUDGE || (y - point.y).abs() > NUDGE {
                    STOP.store(true, Ordering::Relaxed);
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN
            | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_TOUCH | WM_CLOSE
                if !preview =>
            {
                STOP.store(true, Ordering::Relaxed);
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
