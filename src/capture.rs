//! Takes a picture of the desktop, for the opening dissolve. The picture stays
//! in memory and is never written anywhere.

use crate::gpu::Picture;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

/// Returns `None` when Windows will not hand over the screen, as happens on
/// the secure desktop.
pub fn desktop(area: RECT) -> Option<Picture> {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    if width <= 0 || height <= 0 {
        return None;
    }
    // SAFETY: Every object made here is checked or harmless when null, and is released before
    // returning. `bits` is read only once the section is known to exist, as `width * height * 4`
    // bytes, and copied before the section is deleted.
    unsafe {
        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Negative means that the top row comes first.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);

        let mut picture = None;
        if !bitmap.is_null() && !bits.is_null() {
            let previous = SelectObject(memory, bitmap);
            let copied = BitBlt(
                memory,
                0,
                0,
                width,
                height,
                screen,
                area.left,
                area.top,
                SRCCOPY | CAPTUREBLT,
            );
            if copied != 0 {
                GdiFlush();
                let length = width as usize * height as usize * 4;
                let mut pixels = std::slice::from_raw_parts(bits.cast::<u8>(), length).to_vec();
                pixels
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .for_each(|p| p[3] = 255);
                picture = Some(Picture {
                    width: width as u32,
                    height: height as u32,
                    pixels,
                });
            }
            SelectObject(memory, previous);
        }
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
        picture
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_the_screen() {
        // A build server has no desktop to look at.
        if std::env::var_os("CI").is_some() {
            return;
        }
        let area = RECT {
            left: 0,
            top: 0,
            right: 320,
            bottom: 200,
        };
        let picture = desktop(area).expect("no picture of the screen");
        assert_eq!((picture.width, picture.height), (320, 200));
        assert_eq!(picture.pixels.len(), 320 * 200 * 4);
        assert!(picture.pixels.chunks(4).any(|p| p[..3] != [0, 0, 0]));
    }
}
