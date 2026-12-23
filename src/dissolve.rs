//! The opening: symbols run in from the left, one row at a time, tearing the
//! desktop away and leaving the stream behind them. A few rows go first and
//! the rest follow.
//!
//! This only says how far each row has got. Drawing it is up to `gpu.rs`.

use crate::stream::{CELL_WIDTH, LAYERS, ROW_HEIGHT, row_top, unit};

/// How long the opening takes, from the first probe to a fully covered screen.
pub const SECONDS: f64 = 11.0;

/// The share of the opening spent probing before anything tears.
pub const LEAD: f32 = 0.18;

/// The most rows a screen can have. The shader has room for this many.
pub const MAX_ROWS: usize = 256;

/// How far behind its head a row is still settling, in symbol sizes. Every
/// head travels this much past the right edge, so that the row can finish.
pub const TRAIL: f32 = 18.0;

/// Where a row that has not started is said to be.
pub const WAITING: f32 = -100_000.0;

/// How the connection gets through, as (time, progress) pairs, both running from zero to
/// one. Flat stretches are stalls and steep ones are lurches. It struggles at
/// first and steadies towards the end.
const LINK: [(f32, f32); 19] = [
    (0.00, 0.00),
    (0.05, 0.04),
    (0.13, 0.04),
    (0.15, 0.11),
    (0.19, 0.11),
    (0.21, 0.14),
    (0.30, 0.14),
    (0.32, 0.24),
    (0.39, 0.29),
    (0.47, 0.29),
    (0.49, 0.42),
    (0.55, 0.46),
    (0.60, 0.46),
    (0.62, 0.60),
    (0.70, 0.71),
    (0.74, 0.71),
    (0.76, 0.81),
    (0.88, 0.91),
    (1.00, 1.00),
];

/// The progress that has got through at a given time.
fn link(time: f32) -> f32 {
    let after = LINK.iter().position(|&(t, _)| t > time);
    match after {
        Some(0) => 0.0,
        Some(i) => {
            let ((t0, p0), (t1, p1)) = (LINK[i - 1], LINK[i]);
            p0 + (p1 - p0) * (time - t0) / (t1 - t0)
        }
        None => 1.0,
    }
}

/// The time on the `LINK` table for a point in the whole opening.
fn link_time(progress: f32) -> f32 {
    (progress - LEAD) / (1.0 - LEAD)
}

/// When each stall begins, as progress through the whole opening.
pub fn stall_starts() -> impl Iterator<Item = f32> {
    LINK.windows(2)
        .filter(|pair| pair[0].1 == pair[1].1)
        .map(|pair| LEAD + pair[0].0 * (1.0 - LEAD))
}

/// Whether nothing is getting through at this moment.
pub fn stalled(progress: f32) -> bool {
    let time = link_time(progress);
    LINK.windows(2)
        .any(|pair| pair[0].1 == pair[1].1 && (pair[0].0..pair[1].0).contains(&time))
}

/// The share of rows whose connection drops after being made.
const UNRELIABLE: f32 = 0.4;
/// How long a reconnecting row takes to catch up, on the `LINK` time scale.
const RECOVERY: f32 = 0.09;
/// How long before a row drops that it starts to misbehave.
const WARNING: f32 = 0.04;

/// A dropped connection, on the `LINK` time scale.
#[derive(Clone, Copy)]
struct Failure {
    at: f32,
    down: f32,
}

struct Row {
    /// When the row sets off, and how long it takes, as fractions of the whole.
    start: f32,
    travel: f32,
    /// The head moves in hops of this many pixels.
    hop: f32,
    failure: Option<Failure>,
}

pub struct Tear {
    rows: Vec<Row>,
    /// The height of a row and the top of the first one, matching the front
    /// layer of the stream.
    pub row_height: f32,
    pub top: f32,
    width: f32,
    symbol: f32,
}

impl Tear {
    pub fn new(width: f32, height: f32, symbol: f32, seed: u64) -> Self {
        let row_height = symbol * ROW_HEIGHT;
        let top = row_top(LAYERS.len() - 1, row_height);
        let count = (((height - top) / row_height).ceil() as usize).min(MAX_ROWS);

        // Give the rows their turns in a shuffled order.
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by_key(|&r| unit_of(seed, r, 0).to_bits());
        let mut rows: Vec<Row> = (0..count)
            .map(|_| Row {
                start: 0.0,
                travel: 1.0,
                hop: 1.0,
                failure: None,
            })
            .collect();
        for (turn, &r) in order.iter().enumerate() {
            // The square root spaces the first rows far apart and crowds the
            // later ones together, so the tearing builds up.
            let start = 0.55 * (turn as f32 / count as f32).sqrt();
            let slowest = 1.0 - start;
            let travel = 0.40 + (slowest - 0.40) * unit_of(seed, r, 1);
            // Each row hops a different number of cells at a time.
            let hop = symbol * CELL_WIDTH * (1.0 + 3.0 * unit_of(seed, r, 2)).floor();
            let failure = (unit_of(seed, r, 3) < UNRELIABLE).then(|| Failure {
                at: 0.32 + 0.40 * unit_of(seed, r, 4),
                down: 0.05 + 0.09 * unit_of(seed, r, 5),
            });
            rows[r] = Row {
                start,
                travel,
                hop,
                failure,
            };
        }

        Self {
            rows,
            row_height,
            top,
            width,
            symbol,
        }
    }

    pub fn rows(&self) -> usize {
        self.rows.len()
    }

    /// The x position of a row's leading symbol when the whole opening is
    /// `progress` of the way through, from 0 to 1. It moves in fits and
    /// starts, and a row that loses its connection goes back to waiting before
    /// it tries again.
    pub fn head(&self, row: usize, progress: f32) -> f32 {
        let Some(row) = self.rows.get(row) else {
            return WAITING;
        };
        let along = ((link(link_time(progress)) - row.start) / row.travel).min(1.0);
        if progress >= 1.0 {
            return self.end();
        }
        if along <= 0.0 {
            return WAITING;
        }
        // Set off gently, then pick up speed.
        let eased = along * (0.35 + 0.65 * along);
        let smooth = eased * (self.end() + self.symbol);
        let head = -self.symbol + (smooth / row.hop).floor() * row.hop;

        let Some(Failure { at, down }) = row.failure else {
            return head;
        };
        let since = link_time(progress) - at;
        if since < 0.0 || since >= down + RECOVERY {
            head
        } else if since < down {
            WAITING
        } else {
            // Run in again from the left, quickly.
            -self.symbol + (head + self.symbol) * (since - down) / RECOVERY
        }
    }

    /// Whether a row is about to drop, or is struggling back.
    pub fn failing(&self, row: usize, progress: f32) -> bool {
        let Some(Failure { at, down }) = self.rows.get(row).and_then(|r| r.failure) else {
            return false;
        };
        let since = link_time(progress) - at;
        (-WARNING..down + RECOVERY).contains(&since)
    }

    /// Where every head finishes.
    fn end(&self) -> f32 {
        self.width + TRAIL * self.symbol
    }
}

fn unit_of(seed: u64, row: usize, salt: u64) -> f32 {
    unit(crate::stream::hash(seed, row as i64, 0, 100 + salt))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tear() -> Tear {
        Tear::new(3440.0, 1440.0, 44.0, 9)
    }

    /// The point in the opening that matches a time on the `LINK` table.
    fn at(time: f32) -> f32 {
        LEAD + time * (1.0 - LEAD)
    }

    /// How many rows have set off, whether or not they have since dropped.
    fn started(tear: &Tear, progress: f32) -> usize {
        (0..tear.rows())
            .filter(|&r| (0..=100).any(|i| tear.head(r, progress * i as f32 / 100.0) > WAITING))
            .count()
    }

    #[test]
    fn begins_with_the_desktop_untouched() {
        assert_eq!(started(&tear(), 0.0), 0);
        assert_eq!(started(&tear(), LEAD), 0);
    }

    #[test]
    fn a_few_rows_lead_and_the_rest_follow() {
        let tear = tear();
        let early = started(&tear, at(0.1));
        assert!((1..=3).contains(&early), "{early}");
        assert!(started(&tear, at(0.3)) < tear.rows() / 2);
        assert_eq!(started(&tear, at(0.75)), tear.rows());
    }

    #[test]
    fn some_rows_drop_and_reconnect() {
        let tear = tear();
        let mut dropped = 0;
        for row in 0..tear.rows() {
            let mut connected = false;
            let mut lost = false;
            for step in 0..=1000 {
                let waiting = tear.head(row, step as f32 / 1000.0) <= WAITING;
                lost |= connected && waiting;
                connected |= !waiting;
            }
            dropped += usize::from(lost);
        }
        assert!((3..=tear.rows() * 2 / 3).contains(&dropped), "{dropped}");
    }

    #[test]
    fn reliable_heads_only_move_forward() {
        let tear = tear();
        for row in (0..tear.rows()).filter(|&r| tear.rows[r].failure.is_none()) {
            let mut last = WAITING;
            for step in 0..=200 {
                let head = tear.head(row, step as f32 / 200.0);
                assert!(head >= last);
                last = head;
            }
        }
    }

    #[test]
    fn the_connection_stalls_and_lurches() {
        let mut tear = tear();
        tear.rows.iter_mut().for_each(|r| r.failure = None);
        let row = (0..tear.rows())
            .find(|&r| tear.head(r, at(0.08)) > WAITING)
            .unwrap();
        assert!(stalled(at(0.08)));
        assert_eq!(tear.head(row, at(0.06)), tear.head(row, at(0.12)));
        assert!(tear.head(row, at(0.16)) - tear.head(row, at(0.12)) > 100.0);
        assert!(!stalled(at(0.99)));
        assert!(LINK.windows(2).all(|p| p[0].0 < p[1].0 && p[0].1 <= p[1].1));
    }

    #[test]
    fn every_row_finishes_past_the_right_edge() {
        let tear = tear();
        for row in 0..tear.rows() {
            assert!(tear.head(row, 0.999) > 3440.0);
            assert_eq!(tear.head(row, 1.0), 3440.0 + TRAIL * 44.0);
        }
    }
}
