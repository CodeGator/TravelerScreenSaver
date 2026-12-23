//! The fake data stream: several layers of symbols at different depths, all
//! gliding left to right.
//!
//! Nothing is stored. What a cell holds is worked out from its layer, row,
//! column and the time, so the stream never runs out. No Windows or GPU code
//! lives here.

/// How one depth of the stream looks and moves.
pub struct Layer {
    /// Symbol size, as a fraction of the front layer's.
    pub scale: f32,
    /// Speed, as a fraction of the front layer's.
    pub speed: f32,
    pub opacity: f32,
    /// How much of the layer is missing data, from 0 to 1.
    pub gaps: f32,
    /// How far the color is lifted from the chosen color towards white.
    pub whiten: f32,
    /// How far behind the opening tear this layer appears, in symbol sizes.
    pub lag: f32,
}

/// Back to front. The last one is the data being looked at.
pub const LAYERS: [Layer; 4] = [
    Layer {
        scale: 0.50,
        speed: 0.30,
        opacity: 0.20,
        gaps: 0.30,
        whiten: 0.0,
        lag: 11.0,
    },
    Layer {
        scale: 0.64,
        speed: 0.46,
        opacity: 0.26,
        gaps: 0.36,
        whiten: 0.0,
        lag: 8.0,
    },
    Layer {
        scale: 0.80,
        speed: 0.68,
        opacity: 0.34,
        gaps: 0.42,
        whiten: 0.05,
        lag: 5.0,
    },
    Layer {
        scale: 1.00,
        speed: 1.00,
        opacity: 0.93,
        gaps: 0.24,
        whiten: 0.50,
        lag: 4.0,
    },
];

/// Cell width and row height, in multiples of the symbol size.
pub const CELL_WIDTH: f32 = 1.12;
pub const ROW_HEIGHT: f32 = 1.55;

/// Missing data comes in runs about this many cells long.
const GAP_RUN: f32 = 5.0;
/// The share of cells whose symbol keeps changing.
const LIVE: f32 = 0.10;

/// The share of symbols that drop out on their way across, and how many cell
/// widths they take to fade.
const DROPOUTS: f32 = 0.4;
const DROP_FADE: f32 = 1.0;
/// The share of empty places that get a symbol partway across, which then
/// stays. It appears over the same distance that a dropout fades.
const FILL_INS: f32 = 0.3;

/// One visible symbol.
#[derive(Debug, PartialEq)]
pub struct Cell {
    /// Which cell of the layer this is, staying with it as it moves.
    pub row: i64,
    pub column: i64,
    /// The top left corner, in pixels.
    pub x: f32,
    pub y: f32,
    /// Picks the symbol. The renderer wraps it to the symbols it has.
    pub glyph: u32,
    /// From 0 to 1, so that the data is not evenly lit.
    pub brightness: f32,
}

/// The top of a layer's first row. Each layer is shifted down by a different
/// amount so that rows do not line up.
pub fn row_top(depth: usize, row_height: f32) -> f32 {
    -row_height * (0.15 + 0.23 * depth as f32)
}

/// What is on screen for one layer at one moment.
pub struct View {
    pub width: f32,
    pub height: f32,
    /// The front layer's symbol size in pixels.
    pub symbol: f32,
    /// The front layer's speed in pixels per second.
    pub speed: f32,
    pub seconds: f64,
    /// Makes each monitor show different data.
    pub seed: u64,
}

impl View {
    pub fn cells(&self, depth: usize) -> impl Iterator<Item = Cell> + '_ {
        let layer = &LAYERS[depth];
        let size = self.symbol * layer.scale;
        let (cell, row) = (size * CELL_WIDTH, size * ROW_HEIGHT);
        let travelled = self.seconds * f64::from(self.speed * layer.speed);
        let seed = self.seed.wrapping_mul(31).wrapping_add(depth as u64);

        let top = row_top(depth, row);
        let rows = ((self.height - top) / row).ceil() as i64;

        // New data enters on the left, so its column numbers run negative.
        let first = ((-f64::from(cell) - travelled) / f64::from(cell)).floor() as i64;
        let last = ((f64::from(self.width) - travelled) / f64::from(cell)).ceil() as i64;

        (0..rows).flat_map(move |r| {
            (first..=last).filter_map(move |column| {
                let empty = is_gap(seed, r, column, layer.gaps);
                if empty && unit(hash(seed, r, column, 10)) >= FILL_INS {
                    return None;
                }
                let own = hash(seed, r, column, 1);
                let mut glyph = hash(seed, r, column, 2);
                if unit(own) < LIVE {
                    let period = 0.3 + 1.5 * f64::from(unit(own >> 24));
                    let turn = (self.seconds / period) as i64;
                    glyph = hash(seed, r, column, 3 + turn as u64);
                }
                let x = (column as f64 * f64::from(cell) + travelled) as f32;
                // Some symbols fade out partway across the screen.
                let mut brightness = 0.62 + 0.38 * unit(own >> 40);
                let at = self.width * (0.1 + 0.85 * unit(own >> 8));
                let passed = ((x - at) / (DROP_FADE * cell)).clamp(0.0, 1.0);
                if empty {
                    // A symbol turns up in a place that was empty.
                    brightness *= passed;
                } else if unit(hash(seed, r, column, 9)) < DROPOUTS {
                    brightness *= 1.0 - passed;
                }
                if brightness <= 0.0 {
                    return None;
                }
                Some(Cell {
                    row: r,
                    column,
                    x,
                    y: top + r as f32 * row,
                    glyph: glyph as u32,
                    brightness,
                })
            })
        })
    }
}

/// Smooth noise along each row, so that gaps come in runs.
fn is_gap(seed: u64, row: i64, column: i64, share: f32) -> bool {
    let position = column as f32 / GAP_RUN;
    let start = position.floor();
    let blend = position - start;
    let blend = blend * blend * (3.0 - 2.0 * blend);
    let a = unit(hash(seed, row, start as i64, 7));
    let b = unit(hash(seed, row, start as i64 + 1, 7));
    // Blending two values bunches them around the middle. Stretch the share
    // to match, so that `share` stays close to the real fraction of gaps.
    let value = a + (b - a) * blend;
    let limit = 0.5 + (share - 0.5) * 0.75;
    // A few single cells drop out too.
    value < limit || unit(hash(seed, row, column, 8)) < 0.04
}

/// A well mixed number for one cell.
pub fn hash(seed: u64, row: i64, column: i64, salt: u64) -> u64 {
    let mut x = seed
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add((row as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
        .wrapping_add((column as u64).wrapping_mul(0x94D0_49BB_1331_11EB))
        .wrapping_add(salt.wrapping_mul(0xD6E8_FEB8_6659_FD93));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The low 16 bits of a hash as a number from 0 to 1.
pub fn unit(hash: u64) -> f32 {
    (hash & 0xFFFF) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(seconds: f64) -> View {
        View {
            width: 1920.0,
            height: 1080.0,
            symbol: 32.0,
            speed: 64.0,
            seconds,
            seed: 5,
        }
    }

    #[test]
    fn data_glides_to_the_right() {
        for (depth, layer) in LAYERS.iter().enumerate() {
            let before: Vec<Cell> = view(10.0).cells(depth).collect();
            let after: Vec<Cell> = view(10.01).cells(depth).collect();
            let step = 0.01 * 64.0 * layer.speed;
            let moved = before
                .iter()
                .filter(|a| {
                    after
                        .iter()
                        .any(|b| a.y == b.y && (b.x - a.x - step).abs() < 0.01)
                })
                .count();
            assert!(moved * 10 >= before.len() * 9, "layer {depth}");
        }
    }

    #[test]
    fn deeper_layers_move_slower_and_are_smaller() {
        for pair in LAYERS.windows(2) {
            assert!(pair[0].speed < pair[1].speed);
            assert!(pair[0].scale < pair[1].scale);
        }
    }

    #[test]
    fn layers_have_gaps_but_are_mostly_filled() {
        for layer in &LAYERS {
            let total = 40_000;
            let gaps = (0..total)
                .filter(|&i| is_gap(9, i64::from(i / 200), i64::from(i % 200), layer.gaps))
                .count();
            let share = gaps as f32 / total as f32;
            assert!((share - layer.gaps).abs() < 0.1, "{share} {}", layer.gaps);
        }
    }

    #[test]
    fn some_symbols_drop_out_as_they_cross() {
        for depth in 0..LAYERS.len() {
            let cells: Vec<Cell> = view(1_000.0).cells(depth).collect();
            // Fewer cells survive on the right than on the left.
            let count = |lo: f32, hi: f32| {
                cells
                    .iter()
                    .filter(|c| (lo..hi).contains(&(c.x / 1920.0)))
                    .count()
            };
            assert!(count(0.85, 1.0) < count(0.0, 0.15), "layer {depth}");
        }
    }

    #[test]
    fn the_screen_is_covered_after_running_a_long_time() {
        let cells: Vec<Cell> = view(1_000_000.0).cells(3).collect();
        assert!(cells.iter().any(|c| c.x < 40.0));
        assert!(cells.iter().any(|c| c.x > 1880.0));
        assert!(cells.iter().any(|c| c.y < 40.0));
        assert!(cells.iter().any(|c| c.y > 1030.0));
    }
}
