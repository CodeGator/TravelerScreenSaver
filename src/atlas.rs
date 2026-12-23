//! Turns the Travelers font into one picture of every symbol, with the glow
//! already added. Deeper layers get blurrier copies.

use crate::stream::LAYERS;

static FONT: &[u8] = include_bytes!("../fonts/MarsVoyager Travelers.ttf");

const CHARS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890";

/// The height of the tallest symbol, and the room around it for the glow.
pub const GLYPH: usize = 64;
pub const PAD: usize = 24;
/// Each symbol sits in a square tile of this size.
pub const TILE: usize = GLYPH + 2 * PAD;
/// Tiles across and down. Each layer takes `ROWS_PER_LAYER` rows.
pub const COLUMNS: usize = 16;
pub const ROWS_PER_LAYER: usize = 4;
pub const SIZE: usize = TILE * COLUMNS;
pub const MIPS: u32 = 4;

/// How blurred the symbol itself is in each layer, back to front.
const SOFTNESS: [usize; LAYERS.len()] = [3, 2, 1, 0];

pub struct Atlas {
    /// One byte of coverage per pixel, for each mip level.
    pub mips: Vec<Vec<u8>>,
    /// How many symbols there are.
    pub glyphs: u32,
}

impl Atlas {
    pub fn build() -> Result<Self, String> {
        let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default())?;

        // Scale the font so that its tallest symbol is GLYPH pixels high.
        let tallest = CHARS
            .chars()
            .map(|c| font.metrics(c, 100.0).height)
            .max()
            .unwrap_or(0)
            .max(1);
        let px = 100.0 * GLYPH as f32 / tallest as f32;

        let symbols: Vec<_> = CHARS
            .chars()
            .map(|c| font.rasterize(c, px))
            .filter(|(metrics, _)| metrics.width > 0 && metrics.height > 0)
            .take(COLUMNS * ROWS_PER_LAYER)
            .collect();
        if symbols.is_empty() {
            return Err("The embedded font has no symbols.".to_string());
        }
        // Keep the symbols on a shared baseline, centered as a group.
        let low = symbols.iter().map(|(m, _)| m.ymin).min().unwrap_or(0);
        let high = symbols
            .iter()
            .map(|(m, _)| m.ymin + m.height as i32)
            .max()
            .unwrap_or(0);
        let baseline = (TILE as i32 + high + low) / 2;

        let mut pixels = vec![0u8; SIZE * SIZE];
        for (index, (metrics, coverage)) in symbols.iter().enumerate() {
            let mut sharp = vec![0f32; TILE * TILE];
            let left = (TILE.saturating_sub(metrics.width)) / 2;
            let top = baseline - metrics.ymin - metrics.height as i32;
            for y in 0..metrics.height {
                for x in 0..metrics.width {
                    let (tx, ty) = (left + x, top + y as i32);
                    if tx < TILE && (0..TILE as i32).contains(&ty) {
                        sharp[ty as usize * TILE + tx] =
                            f32::from(coverage[y * metrics.width + x]) / 255.0;
                    }
                }
            }

            let halo = blur(&sharp, 6);
            for (depth, &softness) in SOFTNESS.iter().enumerate() {
                let core = blur(&sharp, softness);
                let column = index % COLUMNS;
                let row = depth * ROWS_PER_LAYER + index / COLUMNS;
                for y in 0..TILE {
                    for x in 0..TILE {
                        let i = y * TILE + x;
                        let value = core[i].max((halo[i] * 1.3).min(0.45));
                        pixels[(row * TILE + y) * SIZE + column * TILE + x] =
                            (value.min(1.0) * 255.0).round() as u8;
                    }
                }
            }
        }

        let mut mips = vec![pixels];
        for level in 1..MIPS {
            let previous = &mips[level as usize - 1];
            mips.push(halve(previous, SIZE >> (level - 1)));
        }
        Ok(Self {
            mips,
            glyphs: symbols.len() as u32,
        })
    }
}

/// Three box blurs in a row, which is close to a Gaussian blur.
fn blur(source: &[f32], radius: usize) -> Vec<f32> {
    let mut image = source.to_vec();
    if radius == 0 {
        return image;
    }
    let radius = radius as isize;
    let mut next = vec![0f32; image.len()];
    for _ in 0..3 {
        for (step, line) in [(1, TILE), (TILE, 1)] {
            for l in 0..TILE {
                for p in 0..TILE as isize {
                    let sum: f32 = (p - radius..=p + radius)
                        .filter(|q| (0..TILE as isize).contains(q))
                        .map(|q| image[l * line + q as usize * step])
                        .sum();
                    next[l * line + p as usize * step] = sum / (2 * radius + 1) as f32;
                }
            }
            std::mem::swap(&mut image, &mut next);
        }
    }
    image
}

/// The next mip level down.
fn halve(pixels: &[u8], size: usize) -> Vec<u8> {
    let half = size / 2;
    let mut result = vec![0u8; half * half];
    for y in 0..half {
        for x in 0..half {
            let at = |dx, dy| u32::from(pixels[(y * 2 + dy) * size + x * 2 + dx]);
            result[y * half + x] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_symbols_that_get_softer_with_depth() {
        let atlas = Atlas::build().unwrap();
        assert!(atlas.glyphs >= 36, "{}", atlas.glyphs);
        assert_eq!(atlas.mips.len(), MIPS as usize);
        let solid = |depth: usize| {
            let rows = depth * ROWS_PER_LAYER * TILE..(depth + 1) * ROWS_PER_LAYER * TILE;
            atlas.mips[0][rows.start * SIZE..rows.end * SIZE]
                .iter()
                .filter(|&&p| p > 230)
                .count()
        };
        assert!(solid(3) > solid(2));
        assert!(solid(2) > solid(0));
    }
}
