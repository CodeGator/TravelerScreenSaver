//! Interference: rows of data jumping sideways while the connection is being
//! made, and the collapse that kills the stream when the user comes back.

use crate::dissolve;
use crate::stream::{hash, unit};

/// How long the collapse takes. The desktop should come back quickly.
pub const COLLAPSE_SECONDS: f64 = 0.55;

/// How far to move a row sideways during the opening, in pixels. Usually zero.
pub fn opening_shift(
    seed: u64,
    row: usize,
    seconds: f64,
    progress: f32,
    failing: bool,
    symbol: f32,
) -> f32 {
    // Settle down before the opening ends.
    if progress >= 0.96 {
        return 0.0;
    }
    let beat = (seconds * 11.0) as u64;
    let roll = hash(seed, row as i64, beat as i64, 300);
    let chance = if failing {
        0.85
    } else if dissolve::stalled(progress) {
        0.22
    } else {
        0.07
    };
    if unit(roll) >= chance {
        return 0.0;
    }
    (unit(roll >> 16) - 0.5) * 7.0 * symbol
}

/// Whether a row has been lost, `collapse` of the way through the collapse,
/// from 0 to 1. Rows go one by one after a first moment of shaking, and all
/// are gone by the end.
pub fn row_lost(seed: u64, row: usize, collapse: f32) -> bool {
    collapse >= 0.22 + 0.73 * unit(hash(seed, row as i64, 0, 301))
}

/// How far a row that is still there has been thrown sideways.
pub fn collapse_shift(seed: u64, row: usize, seconds: f64, collapse: f32, width: f32) -> f32 {
    let beat = (seconds * 30.0) as i64;
    let roll = hash(seed, row as i64, beat, 302);
    let throw = if unit(roll >> 32) < 0.3 { 0.45 } else { 0.08 };
    (unit(roll) - 0.5) * width * throw * (0.4 + collapse)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_collapse_takes_every_row() {
        for row in 0..100 {
            assert!(!row_lost(3, row, 0.0));
            assert!(!row_lost(3, row, 0.2));
            assert!(row_lost(3, row, 0.96));
        }
        let half = (0..100).filter(|&r| row_lost(3, r, 0.6)).count();
        assert!((30..80).contains(&half), "{half}");
    }

    #[test]
    fn the_opening_settles_down() {
        let shifted = |progress: f32, failing| {
            (0..1000)
                .filter(|&i| {
                    opening_shift(3, i % 30, i as f64 * 0.1, progress, failing, 44.0) != 0.0
                })
                .count()
        };
        assert!(shifted(0.5, true) > 700);
        assert!((20..350).contains(&shifted(0.5, false)));
        assert_eq!(shifted(0.99, true), 0);
    }
}
