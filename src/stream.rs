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
/// The share of front symbols, above a blank place, that swap places with it, and how many cell
/// widths they take to do it, flashing as they go.
const SWAPS: f32 = 0.05;
const SWAP_SPAN: f32 = 1.5;

/// The share of symbols that are turned a quarter, a half or three quarters of the way round
/// when the data is made.
const TURNED: f32 = 0.08;
/// The share of symbols that, as they cross the screen, spin all the way round once. They spin
/// over `SPIN_SPAN` cell widths, and then their glow flashes, fading over `PULSE_SPAN` more.
const SPINS: f32 = 0.0002;
const SPIN_SPAN: f32 = 1.0;
const PULSE_SPAN: f32 = 2.5;

/// Very rarely a line of any layer glitches: for a moment it tears sideways in pieces and
/// its symbols flicker, then it comes back. Each line gets a chance in every `GLITCH_PERIOD`
/// seconds, and the glitch lasts `GLITCH_SECONDS`.
const GLITCHES: f32 = 0.0007;
const GLITCH_PERIOD: f64 = 3.0;
const GLITCH_SECONDS: f64 = 0.45;
/// How far a piece of a glitching line may be thrown, in cell widths, and how many cells are in
/// a piece.
const GLITCH_THROW: f32 = 2.0;
const GLITCH_PIECE: i64 = 5;

/// How far through its glitch a line is, from 0 to 1, if it is glitching.
fn glitching(seed: u64, row: i64, seconds: f64) -> Option<f32> {
    let period = (seconds / GLITCH_PERIOD).floor();
    let chance = hash(seed, row, period as i64, 30);
    if unit(chance) >= GLITCHES {
        return None;
    }
    let start =
        f64::from(unit(hash(seed, row, period as i64, 31))) * (GLITCH_PERIOD - GLITCH_SECONDS);
    let done = (seconds - period * GLITCH_PERIOD - start) / GLITCH_SECONDS;
    (0.0..1.0).contains(&done).then_some(done as f32)
}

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
    /// From 0 to 1: how much the symbol flashes, as it swaps places with a blank.
    pub flash: f32,
    /// From -1 to 1: how far this swap's color is turned from the glow's opposite, so that
    /// the flashes are not all one color.
    pub shift: f32,
    /// How far the symbol is turned, in radians.
    pub turn: f32,
    /// From 0 to 1: how much its glow flashes, after it has spun.
    pub pulse: f32,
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

        let front = depth == LAYERS.len() - 1;
        (0..rows).flat_map(move |r| {
            let glitch = glitching(seed, r, self.seconds);
            (first..=last).filter_map(move |column| {
                let empty = is_gap(seed, r, column, layer.gaps);
                if empty && unit(hash(seed, r, column, 10)) >= FILL_INS {
                    return None;
                }
                let own = hash(seed, r, column, 1);
                let mut glyph = hash(seed, r, column, 2);
                let quarters = if unit(hash(seed, r, column, 70)) < TURNED {
                    1 + (hash(seed, r, column, 71) >> 20) % 3
                } else {
                    0
                };
                let spins = unit(hash(seed, r, column, 72)) < SPINS;
                // A turned or spinning symbol keeps its own shape, so that it can be seen turning.
                if unit(own) < LIVE && quarters == 0 && !spins {
                    let period = 0.3 + 1.5 * f64::from(unit(own >> 24));
                    let turn = (self.seconds / period) as i64;
                    glyph = hash(seed, r, column, 3 + turn as u64);
                }
                let mut x = (column as f64 * f64::from(cell) + travelled) as f32;
                let plain_x = x;
                if let Some(done) = glitch {
                    // Pieces of the line are thrown about, more at the middle of the glitch.
                    let strength = (std::f32::consts::PI * done).sin();
                    let step = (self.seconds * 30.0) as u64;
                    let piece = hash(seed, r, column.div_euclid(GLITCH_PIECE), 40 + step);
                    x += (2.0 * unit(piece) - 1.0) * GLITCH_THROW * cell * strength;
                    if unit(hash(seed, r, column, 50 + step)) < 0.5 * strength {
                        glyph = hash(seed, r, column, 60 + step);
                    }
                }
                // Some symbols fade out partway across the screen.
                let mut brightness = 0.62 + 0.38 * unit(own >> 40);
                let at = self.width * (0.1 + 0.85 * unit(own >> 8));
                let passed = ((plain_x - at) / (DROP_FADE * cell)).clamp(0.0, 1.0);
                if empty {
                    // A symbol turns up in a place that was empty.
                    brightness *= passed;
                } else if unit(hash(seed, r, column, 9)) < DROPOUTS {
                    brightness *= 1.0 - passed;
                }
                if brightness <= 0.0 {
                    return None;
                }
                // Now and then a symbol swaps places with the blank below it.
                let mut y = top + r as f32 * row;
                let mut flash = 0.0;
                if front
                    && !empty
                    && unit(hash(seed, r, column, 20)) < SWAPS
                    && is_hole(seed, r + 1, column, layer.gaps)
                {
                    let at = self.width * (0.1 + 0.85 * unit(hash(seed, r, column, 21)));
                    let done = ((plain_x - at) / (SWAP_SPAN * cell)).clamp(0.0, 1.0);
                    y += done * done * (3.0 - 2.0 * done) * row;
                    flash = (std::f32::consts::PI * done).sin().max(0.0);
                }
                // Some are made turned, and a very few spin as they cross.
                let mut turn = quarters as f32 * std::f32::consts::FRAC_PI_2;
                let mut pulse = 0.0;
                if spins {
                    let at = self.width * (0.1 + 0.85 * unit(hash(seed, r, column, 73)));
                    let along = (plain_x - at) / cell;
                    let done = (along / SPIN_SPAN).clamp(0.0, 1.0);
                    turn += done * done * (3.0 - 2.0 * done) * std::f32::consts::TAU;
                    let fading = ((along - SPIN_SPAN) / PULSE_SPAN).clamp(0.0, 1.0);
                    if along > SPIN_SPAN {
                        pulse = (1.0 - fading).powi(2);
                    }
                }
                Some(Cell {
                    row: r,
                    column,
                    x,
                    y,
                    glyph: glyph as u32,
                    brightness,
                    flash,
                    shift: 2.0 * unit(hash(seed, r, column, 22)) - 1.0,
                    turn,
                    pulse,
                })
            })
        })
    }
}

/// Whether a place stays empty all the way across.
fn is_hole(seed: u64, row: i64, column: i64, share: f32) -> bool {
    is_gap(seed, row, column, share) && unit(hash(seed, row, column, 10)) >= FILL_INS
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
    fn a_few_symbols_swap_places_with_blanks_below() {
        let depth = LAYERS.len() - 1;
        let row = 32.0 * ROW_HEIGHT;
        let (mut flashing, mut total) = (0, 0);
        let mut shifts = Vec::new();
        for step in 0..40 {
            for cell in view(1_000.0 + f64::from(step) * 13.7).cells(depth) {
                total += 1;
                assert!((0.0..=1.0).contains(&cell.flash));
                if cell.flash > 0.0 {
                    flashing += 1;
                    shifts.push(cell.shift);
                    // It moves down, by less than a row, to a place that is empty.
                    let home = row_top(depth, row) + cell.row as f32 * row;
                    assert!(cell.y > home && cell.y < home + row, "{} {home}", cell.y);
                    assert!(is_hole(
                        view(0.0).seed.wrapping_mul(31).wrapping_add(depth as u64),
                        cell.row + 1,
                        cell.column,
                        LAYERS[depth].gaps
                    ));
                }
            }
        }
        assert!(flashing > 0, "none flashed");
        assert!(shifts.iter().any(|&s| s < -0.3) && shifts.iter().any(|&s| s > 0.3));
        assert!(flashing * 200 < total, "{flashing} of {total}");
    }

    #[test]
    fn a_line_very_rarely_glitches_for_a_moment() {
        let (mut glitching_now, mut checked) = (0, 0);
        for row in 0..20 {
            for step in 0..20_000 {
                checked += 1;
                if let Some(done) = glitching(5, row, f64::from(step) * 0.1) {
                    assert!((0.0..1.0).contains(&done));
                    glitching_now += 1;
                }
            }
        }
        assert!(glitching_now > 0, "none glitched");
        assert!(
            glitching_now * 200 < checked,
            "{glitching_now} of {checked}"
        );
    }

    #[test]
    fn a_glitching_line_is_thrown_about_and_then_comes_back() {
        for (depth, layer) in LAYERS.iter().enumerate() {
            let cell = f64::from(32.0 * layer.scale * CELL_WIDTH);
            let travelled = |seconds: f64| seconds * f64::from(64.0 * layer.speed);
            // The first moment, past the start, when the middle of a glitch is under way.
            let (row, seconds) = (0..20)
                .flat_map(|row| (0..60_000).map(move |step| (row, 10.0 + f64::from(step) * 0.05)))
                .find(|&(row, s)| {
                    glitching(5 * 31 + depth as u64, row, s).is_some_and(|d| d > 0.3 && d < 0.7)
                })
                .expect("no glitch in a long time");
            let moved = |row: i64, seconds: f64| {
                view(seconds)
                    .cells(depth)
                    .filter(|c| c.row == row)
                    .filter(|c| {
                        let home = c.column as f64 * cell + travelled(seconds);
                        (f64::from(c.x) - home).abs() > 1.0
                    })
                    .count()
            };
            assert!(moved(row, seconds) > 0, "layer {depth}");
            assert_eq!(moved(row, seconds + 1.0), 0, "layer {depth}");
        }
    }

    #[test]
    fn some_symbols_are_turned_and_a_very_few_spin_and_flash() {
        let (mut turned, mut total, mut pulsing) = (0, 0, 0);
        for step in 0..60 {
            for depth in 0..LAYERS.len() {
                for cell in view(1_000.0 + f64::from(step) * 17.3).cells(depth) {
                    total += 1;
                    assert!(
                        cell.turn >= 0.0
                            && cell.turn
                                <= 3.0 * std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU
                    );
                    assert!((0.0..=1.0).contains(&cell.pulse));
                    if cell.turn > 0.0 {
                        turned += 1;
                    }
                    if cell.pulse > 0.0 {
                        pulsing += 1;
                    }
                }
            }
        }
        let share = turned as f32 / total as f32;
        assert!((0.05..0.12).contains(&share), "{share}");
        assert!(pulsing * 500 < total, "{pulsing} of {total}");
    }

    #[test]
    fn a_spinning_symbol_ends_where_it_began() {
        // Find one that is spinning, and look at it again later, and well before.
        let depth = LAYERS.len() - 1;
        let found = (0..400).find_map(|step| {
            let seconds = 1_000.0 + f64::from(step) * 3.1;
            view(seconds)
                .cells(depth)
                .find(|c| c.turn > 0.5 && c.turn % std::f32::consts::FRAC_PI_2 > 0.1)
                .map(|c| (seconds, c.row, c.column))
        });
        let (seconds, row, column) = found.expect("nothing spun");
        let turn_at = |seconds: f64| {
            view(seconds)
                .cells(depth)
                .find(|c| c.row == row && c.column == column)
                .map(|c| c.turn)
        };
        let quarter = std::f32::consts::FRAC_PI_2;
        for later in [seconds + 20.0, seconds - 20.0] {
            if let Some(turn) = turn_at(later) {
                let off = turn % quarter;
                assert!(off < 0.001 || quarter - off < 0.001, "{turn}");
            }
        }
    }

    #[test]
    fn turned_symbols_keep_their_shape() {
        let depth = LAYERS.len() - 1;
        let shapes = |seconds: f64| {
            view(seconds)
                .cells(depth)
                .filter(|c| c.turn > 0.0)
                .map(|c| (c.row, c.column, c.glyph))
                .collect::<Vec<_>>()
        };
        let (a, b) = (shapes(1_000.0), shapes(1_000.7));
        assert!(!a.is_empty());
        for cell in a {
            if let Some(same) = b.iter().find(|o| o.0 == cell.0 && o.1 == cell.1) {
                assert_eq!(same.2, cell.2);
            }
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
