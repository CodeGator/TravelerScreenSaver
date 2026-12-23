//! The return channel: short packets of small symbols running right to left,
//! in the gaps between rows at every depth, as a listener keeping in step with
//! the talker. During the opening it also probes for a connection.
//!
//! Like the stream, nothing is stored; it is all worked out from the time.

use crate::dissolve;
use crate::stream::{CELL_WIDTH, LAYERS, hash, unit};

/// Symbol size, as a fraction of the size of the layer it travels in.
pub const SCALE: f32 = 0.52;
/// Probes are larger, to be seen against the desktop.
pub const PROBE_SCALE: f32 = 0.80;
/// How many times faster than the front layer the packets move.
const SPEED: f32 = 4.0;
/// The share of possible packets that are sent.
const BUSY: f32 = 0.35;
/// How long a probe takes to cross, as a fraction of the opening.
const FLIGHT: f32 = 0.11;
/// When the first probes set off, before anything has answered.
const CALLS: [f32; 3] = [0.01, 0.07, 0.13];
const LONGEST: u64 = 5;
/// The share of symbols that switch to others as they travel.
const CHANGING: f32 = 0.4;
/// The share of the time that a symbol is missing.
const DROPPED: f32 = 0.12;

#[derive(Debug, PartialEq)]
pub struct Packet {
    /// The left edge of its first symbol, in pixels.
    pub x: f32,
    /// Which gap between rows it is in, counting down from the top.
    pub lane: usize,
    /// Which layer of the stream it travels in, as an index into `LAYERS`.
    pub depth: usize,
    /// How many symbols it has.
    pub length: usize,
    /// Stays with the packet as it moves, to pick its symbols.
    pub id: u64,
}

/// What the symbol at one place in a packet shows at this moment: a number to
/// pick the glyph with, or `None` while it has dropped out.
///
/// Most symbols hold steady. Some switch to another every so often, and any of
/// them can briefly go missing, as on a noisy line.
pub fn symbol(packet: u64, place: usize, seconds: f64) -> Option<u32> {
    let place = place as i64;
    let own = hash(packet, 0, place, 210);
    // Each symbol keeps its own time, so that they do not all change at once.
    let turn = |shift: u32| {
        let pace = 0.35 + 0.75 * f64::from(unit(own >> shift));
        (seconds / pace + f64::from(unit(own >> (shift + 8)))) as i64
    };
    if unit(hash(packet, turn(16), place, 211)) < DROPPED {
        return None;
    }
    let changes = unit(own) < CHANGING;
    let version = if changes { turn(32) } else { 0 };
    Some(hash(packet, version, place, 212) as u32)
}

/// The symbol size of a packet at some depth, given the front layer's. The
/// furthest layers are not shrunk all the way, so that they can still be seen.
pub fn size(depth: usize, symbol: f32) -> f32 {
    symbol * LAYERS[depth].scale.max(0.66) * SCALE
}

/// The distance between the symbols of a packet.
pub fn spacing(size: f32) -> f32 {
    size * CELL_WIDTH * 1.1
}

/// The routine traffic on screen at one moment. `symbol` and `speed` are the
/// front layer's.
pub fn traffic(
    seed: u64,
    lanes: usize,
    width: f32,
    symbol: f32,
    speed: f32,
    seconds: f64,
) -> Vec<Packet> {
    let period = f64::from(width) * 1.2;
    let mut packets = Vec::new();
    for lane in 0..lanes {
        let row = lane as i64;
        // Neighbouring lanes take turns at the depths. Further ones are slower.
        let depth = (lane + (seed % LAYERS.len() as u64) as usize) % LAYERS.len();
        let longest = f64::from(spacing(size(depth, symbol))) * LONGEST as f64;
        let travelled = seconds * f64::from(speed * SPEED * LAYERS[depth].speed);
        let offset = f64::from(unit(hash(seed, row, 0, 200))) * period;
        // Each packet may be up to half a period late, which spaces them
        // unevenly.
        let first = ((travelled - offset - longest) / period).floor() as i64 - 1;
        let last = ((travelled - offset + f64::from(width)) / period).ceil() as i64;
        for k in first..=last {
            let roll = hash(seed, row, k, 201);
            if unit(roll) >= BUSY {
                continue;
            }
            let late = f64::from(unit(roll >> 16)) * 0.5 * period;
            let x = (k as f64 * period + offset + late - travelled) as f32;
            let length = 2 + ((roll >> 32) % (LONGEST - 1)) as usize;
            if x < width && f64::from(x) + longest > 0.0 {
                packets.push(Packet {
                    x,
                    lane,
                    depth,
                    length,
                    id: roll,
                });
            }
        }
    }
    packets
}

/// The probes in flight during the opening: a few calls before anything
/// answers, then a retry each time the connection stalls.
pub fn probes(seed: u64, lanes: usize, width: f32, symbol: f32, progress: f32) -> Vec<Packet> {
    if lanes == 0 {
        return Vec::new();
    }
    let step = spacing(symbol * PROBE_SCALE);
    CALLS
        .into_iter()
        .chain(dissolve::stall_starts())
        .enumerate()
        .filter_map(|(i, launch)| {
            let age = (progress - launch) / FLIGHT;
            if !(0.0..=1.0).contains(&age) {
                return None;
            }
            let id = hash(seed, i as i64, 0, 202);
            let length = 3 + (id % 2) as usize;
            Some(Packet {
                x: width - age * (width + length as f32 * step),
                // Keep clear of the top and bottom edges.
                lane: 1 + (id >> 8) as usize % lanes.saturating_sub(3).max(1),
                depth: LAYERS.len() - 1,
                length,
                id,
            })
        })
        .collect()
}

/// A flurry of acknowledgements heading left from a message that has just
/// been translated, `since` seconds ago.
pub fn flurry(
    seed: u64,
    lanes: std::ops::Range<usize>,
    from: f32,
    symbol: f32,
    since: f64,
) -> Vec<Packet> {
    let step = spacing(size(LAYERS.len() - 1, symbol));
    (0..9u64)
        .filter_map(|i| {
            let id = hash(seed, i as i64, 0, 203);
            let age = since - 0.16 * i as f64;
            let speed = symbol * (24.0 + 12.0 * unit(id >> 8));
            let x = from - age as f32 * speed;
            let length = 2 + (id % 3) as usize;
            (age >= 0.0 && x + length as f32 * step > 0.0).then(|| Packet {
                x,
                lane: lanes.start + (id >> 40) as usize % lanes.len().max(1),
                depth: LAYERS.len() - 1,
                length,
                id,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: f64) -> Vec<Packet> {
        traffic(4, 22, 3440.0, 44.0, 70.0, seconds)
    }

    #[test]
    fn packets_run_from_right_to_left() {
        let (before, after) = (at(100.0), at(100.01));
        assert!(!before.is_empty());
        for packet in &before {
            if let Some(later) = after.iter().find(|p| p.id == packet.id) {
                let step = 2.8 * LAYERS[packet.depth].speed;
                assert!((packet.x - later.x - step).abs() < 0.01);
            }
        }
    }

    #[test]
    fn packets_are_shared_between_the_layers() {
        let mut counts = [0; LAYERS.len()];
        for i in 0..200 {
            at(f64::from(i) * 7.3)
                .iter()
                .for_each(|p| counts[p.depth] += 1);
        }
        let total: usize = counts.iter().sum();
        assert!(counts.iter().all(|&c| c > total / 8), "{counts:?}");
    }

    #[test]
    fn symbols_sometimes_change_or_drop_out() {
        let (mut steady, mut changed, mut missing, mut samples) = (0, 0, 0, 0);
        for packet in 0..500u64 {
            let seen: Vec<_> = (0..100)
                .map(|i| symbol(packet, 1, f64::from(i) * 0.1))
                .collect();
            missing += seen.iter().filter(|s| s.is_none()).count();
            samples += seen.len();
            let mut glyphs: Vec<u32> = seen.into_iter().flatten().collect();
            glyphs.dedup();
            if glyphs.len() > 1 {
                changed += 1;
            } else {
                steady += 1;
            }
        }
        let gone = missing as f32 / samples as f32;
        assert!((0.07..0.17).contains(&gone), "{gone}");
        assert!(steady > changed && changed > 100, "{steady} {changed}");
    }

    #[test]
    fn only_a_few_are_on_screen() {
        let counts: Vec<usize> = (0..200).map(|i| at(f64::from(i) * 7.3).len()).collect();
        let average = counts.iter().sum::<usize>() as f32 / counts.len() as f32;
        assert!((3.0..12.0).contains(&average), "{average}");
        assert!(counts.iter().all(|&c| c <= 20));
    }

    #[test]
    fn probes_call_out_before_the_first_tear() {
        assert!(probes(4, 22, 3440.0, 44.0, 0.0).is_empty());
        assert_eq!(probes(4, 22, 3440.0, 44.0, 0.05).len(), 1);
        assert!(!probes(4, 22, 3440.0, 44.0, 0.15).is_empty());
        assert!(probes(4, 22, 3440.0, 44.0, 1.0).is_empty());
    }
}
