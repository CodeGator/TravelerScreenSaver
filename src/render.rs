//! Drawing, using the same GDI+ calls that WinForms makes for the C# version.

use crate::colors::COLORS;
use crate::effect::Layer;
use crate::options::{FONT_FAMILY, Options};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::Graphics::GdiPlus::*;

static FONT: &[u8] = include_bytes!("../fonts/MarsVoyager Travelers.ttf");

const ARGB32: i32 = 0x0026_200A;
const BLACK: u32 = 0xFF00_0000;
const WHITE: u32 = 0xFFFF_FFFF;
/// .NET's Color.Transparent, which is white with no opacity.
const TRANSPARENT: u32 = 0x00FF_FFFF;
/// The glow is drawn at 1/GLOW_SIZE scale and stretched back up to blur it.
const GLOW_SIZE: i32 = 6;

fn check(status: Status) -> Result<(), String> {
    if status == Ok {
        Result::Ok(())
    } else {
        Result::Err(format!("GDI+ failed with status {status}"))
    }
}

/// Starts GDI+. Call once before creating anything that draws.
pub fn startup() -> Result<(), String> {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    let mut token = 0;
    check(unsafe { GdiplusStartup(&mut token, &input, null_mut()) })
}

pub fn color(name: &str) -> u32 {
    COLORS
        .iter()
        .find(|(n, _)| *n == name)
        .or_else(|| COLORS.iter().find(|(n, _)| *n == "Orange"))
        .map_or(WHITE, |&(_, argb)| argb)
}

pub struct Bitmap(pub *mut GpBitmap);

impl Bitmap {
    pub fn new(width: i32, height: i32) -> Result<Self, String> {
        let mut bitmap = null_mut();
        check(unsafe {
            GdipCreateBitmapFromScan0(width.max(1), height.max(1), 0, ARGB32, null(), &mut bitmap)
        })?;
        Result::Ok(Self(bitmap))
    }

    pub fn graphics(&self) -> Result<Graphics, String> {
        let mut graphics = null_mut();
        check(unsafe { GdipGetImageGraphicsContext(self.0.cast(), &mut graphics) })?;
        Result::Ok(Graphics(graphics))
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { GdipDisposeImage(self.0.cast()) };
    }
}

pub struct Graphics(*mut GpGraphics);

impl Graphics {
    pub fn from_hdc(hdc: HDC) -> Result<Self, String> {
        let mut graphics = null_mut();
        check(unsafe { GdipCreateFromHDC(hdc, &mut graphics) })?;
        Result::Ok(Self(graphics))
    }

    pub fn clear(&self, argb: u32) {
        unsafe { GdipGraphicsClear(self.0, argb) };
    }
}

impl Drop for Graphics {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.0) };
    }
}

struct Pen(*mut GpPen);

impl Pen {
    fn new(argb: u32, width: f32) -> Result<Self, String> {
        let mut pen = null_mut();
        check(unsafe { GdipCreatePen1(argb, width, UnitWorld, &mut pen) })?;
        Result::Ok(Self(pen))
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        unsafe { GdipDeletePen(self.0) };
    }
}

fn font_family() -> Result<*mut GpFontFamily, String> {
    let mut collection = null_mut();
    let mut families = [null_mut(); 4];
    let mut found = 0;
    unsafe {
        check(GdipNewPrivateFontCollection(&mut collection))?;
        check(GdipPrivateAddMemoryFont(
            collection,
            FONT.as_ptr().cast(),
            FONT.len() as i32,
        ))?;
        check(GdipGetFontCollectionFamilyList(
            collection,
            families.len() as i32,
            families.as_mut_ptr(),
            &mut found,
        ))?;
    }
    // The collection lives as long as the process, like the family it owns.
    families[..found as usize]
        .first()
        .copied()
        .ok_or_else(|| "The embedded font could not be loaded.".to_string())
}

fn serif_family() -> Result<*mut GpFontFamily, String> {
    let mut family = null_mut();
    check(unsafe { GdipGetGenericFontFamilySerif(&mut family) })?;
    Result::Ok(family)
}

/// Draws the layers of text for one window.
pub struct Renderer {
    family: *mut GpFontFamily,
    font_size: i32,
    width: i32,
    height: i32,
    /// The footprint of one line of text, in pixels.
    pub line_width: i32,
    pub line_height: i32,
    /// The number of characters in a line.
    pub line_length: usize,
    screen: Bitmap,
    line: Bitmap,
    back_pen: Pen,
    front_pen: Pen,
}

impl Renderer {
    pub fn new(options: &Options, width: i32, height: i32) -> Result<Self, String> {
        let family = if options.font_family == FONT_FAMILY {
            font_family()?
        } else {
            serif_family()?
        };
        let (line_width, line_height, line_length) =
            line_metrics(family, options.font_size, width)?;

        Result::Ok(Self {
            family,
            font_size: options.font_size,
            width,
            height,
            line_width,
            line_height,
            line_length,
            screen: Bitmap::new(width, height)?,
            line: Bitmap::new(line_width / GLOW_SIZE, line_height / GLOW_SIZE)?,
            back_pen: Pen::new(WHITE, 1.0)?,
            front_pen: Pen::new(color(&options.glow_color), 3.0)?,
        })
    }

    pub fn line_count(&self) -> usize {
        (self.height.max(0) as u32).div_ceil(self.line_height as u32) as usize
    }

    /// Paints a whole frame: black, then the faint white layer, then the
    /// colored one.
    pub fn paint(&self, target: &Graphics, back: &Layer, front: &Layer) -> Result<(), String> {
        target.clear(BLACK);
        self.paint_layer(target, back, &self.back_pen, 0.2)?;
        self.paint_layer(target, front, &self.front_pen, 0.6)
    }

    fn paint_layer(
        &self,
        target: &Graphics,
        layer: &Layer,
        pen: &Pen,
        opacity: f32,
    ) -> Result<(), String> {
        {
            let graphics = self.screen.graphics()?;
            graphics.clear(TRANSPARENT);
            for (index, text) in layer.iter().enumerate() {
                self.draw_line(&graphics, index as i32 * self.line_height, pen, text)?;
            }
        }
        draw_with_opacity(target, &self.screen, self.width, self.height, opacity)
    }

    fn draw_line(
        &self,
        graphics: &Graphics,
        top: i32,
        pen: &Pen,
        text: &[char],
    ) -> Result<(), String> {
        let text: Vec<u16> = text.iter().collect::<String>().encode_utf16().collect();
        let scale = 1.0 / GLOW_SIZE as f32;
        let mut path = null_mut();
        let mut format = null_mut();
        let mut shrink = null_mut();
        let mut shift = null_mut();
        let mut brush = null_mut();

        let result = (|| unsafe {
            check(GdipSetSmoothingMode(graphics.0, SmoothingModeAntiAlias))?;
            check(GdipSetInterpolationMode(
                graphics.0,
                InterpolationModeHighQualityBicubic,
            ))?;

            let mut dpi = 0.0;
            check(GdipGetDpiY(graphics.0, &mut dpi))?;
            check(GdipStringFormatGetGenericTypographic(&mut format))?;
            check(GdipCreatePath(FillModeAlternate, &mut path))?;
            let origin = windows_sys::Win32::Graphics::GdiPlus::Rect::default();
            check(GdipAddPathStringI(
                path,
                text.as_ptr(),
                text.len() as i32,
                self.family,
                FontStyleRegular,
                dpi * self.font_size as f32 / 72.0,
                &origin,
                format,
            ))?;

            // Stroke the outline, shrunk, into the small bitmap.
            {
                let small = self.line.graphics()?;
                small.clear(TRANSPARENT);
                check(GdipSetSmoothingMode(small.0, SmoothingModeAntiAlias))?;
                check(GdipCreateMatrix2(
                    scale,
                    0.0,
                    0.0,
                    scale,
                    -scale,
                    -scale,
                    &mut shrink,
                ))?;
                check(GdipSetWorldTransform(small.0, shrink))?;
                check(GdipDrawPath(small.0, pen.0, path))?;
            }

            // Stretch it back to full size, which makes the glow.
            let (mut width, mut height) = (0, 0);
            check(GdipGetImageWidth(self.line.0.cast(), &mut width))?;
            check(GdipGetImageHeight(self.line.0.cast(), &mut height))?;
            check(GdipDrawImageRectRectI(
                graphics.0,
                self.line.0.cast(),
                0,
                top,
                self.line_width,
                self.line_height,
                0,
                0,
                width as i32,
                height as i32,
                UnitPixel,
                null(),
                0,
                null_mut(),
            ))?;

            // Fill black letters on top so they stand out from the glow.
            check(GdipCreateMatrix2(
                1.0, 0.0, 0.0, 1.0, 0.0, top as f32, &mut shift,
            ))?;
            check(GdipTransformPath(path, shift))?;
            check(GdipCreateSolidFill(BLACK, &mut brush))?;
            check(GdipFillPath(graphics.0, brush.cast(), path))
        })();

        unsafe {
            GdipDeleteBrush(brush.cast());
            GdipDeleteMatrix(shift);
            GdipDeleteMatrix(shrink);
            GdipDeletePath(path);
            GdipDeleteStringFormat(format);
        }
        result
    }
}

/// Works out how big a line is and how many characters it holds.
fn line_metrics(
    family: *mut GpFontFamily,
    font_size: i32,
    client_width: i32,
) -> Result<(i32, i32, usize), String> {
    let scratch = Bitmap::new(1, 1)?;
    let graphics = scratch.graphics()?;
    let mut font = null_mut();
    check(unsafe {
        GdipCreateFont(
            family,
            font_size as f32,
            FontStyleRegular,
            UnitPoint,
            &mut font,
        )
    })?;

    let mut length = 0;
    let (mut width, mut height) = (0, 0);
    let mut result = Result::Ok(());
    // Grow a line of Z's until it spans the window.
    while width < client_width && result.is_ok() {
        length += 10;
        let text = vec![u16::from(b'Z'); length];
        let layout = RectF::default();
        let mut bounds = RectF::default();
        result = check(unsafe {
            GdipMeasureString(
                graphics.0,
                text.as_ptr(),
                length as i32,
                font,
                &layout,
                null(),
                &mut bounds,
                null_mut(),
                null_mut(),
            )
        });
        (width, height) = (bounds.Width as i32, bounds.Height as i32);
    }
    unsafe { GdipDeleteFont(font) };
    result?;

    // The font has an odd symbol that likes the ends of lines, so make lines
    // much longer than needed to push it off screen.
    length += (length as f32 * 1.6) as usize;

    // The measured height leaves too much space between lines.
    height -= font_size / 3;

    Result::Ok((width, height.max(1), length))
}

fn draw_with_opacity(
    target: &Graphics,
    image: &Bitmap,
    width: i32,
    height: i32,
    opacity: f32,
) -> Result<(), String> {
    let mut matrix = ColorMatrix::default();
    for i in 0..5 {
        matrix.m[i * 6] = 1.0;
    }
    matrix.m[18] = opacity;

    let mut attributes = null_mut();
    check(unsafe { GdipCreateImageAttributes(&mut attributes) })?;
    let result = check(unsafe {
        GdipSetImageAttributesColorMatrix(
            attributes,
            ColorAdjustTypeBitmap,
            1,
            &matrix,
            null(),
            ColorMatrixFlagsDefault,
        )
    })
    .and_then(|()| {
        check(unsafe {
            GdipDrawImageRectRectI(
                target.0,
                image.0.cast(),
                0,
                0,
                width,
                height,
                0,
                0,
                width,
                height,
                UnitPixel,
                attributes,
                0,
                null_mut(),
            )
        })
    });
    unsafe { GdipDisposeImageAttributes(attributes) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_dotnet_color_names() {
        assert_eq!(color("Orange"), 0xFFFF_A500);
        assert_eq!(color("Lime"), 0xFF00_FF00);
        assert_eq!(color("nonsense"), color("Orange"));
    }

    #[test]
    fn paints_colored_text_on_black() {
        startup().unwrap();
        let renderer = Renderer::new(&Options::default(), 640, 360).unwrap();
        assert!(renderer.line_count() > 1);
        let text: Vec<char> = "Traveler 0067 "
            .chars()
            .cycle()
            .take(renderer.line_length)
            .collect();
        let layer = vec![text; renderer.line_count()];

        let frame = Bitmap::new(640, 360).unwrap();
        renderer
            .paint(&frame.graphics().unwrap(), &layer, &layer)
            .unwrap();

        let mut orange = 0;
        for y in 0..360 {
            for x in 0..640 {
                let mut argb = 0;
                check(unsafe { GdipBitmapGetPixel(frame.0, x, y, &mut argb) }).unwrap();
                let (r, b) = ((argb >> 16) & 0xFF, argb & 0xFF);
                orange += usize::from(r > b + 40);
            }
        }
        assert!(orange > 1000, "{orange}");
    }
}
