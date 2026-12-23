//! The text animation. Nothing here touches Windows, so it is easy to test
//! and a good place to start changing how the screen behaves.

use std::hash::{BuildHasher, RandomState};

const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890";

/// A small xorshift generator. The effect only needs to look random.
pub struct Rng(u64);

impl Rng {
    pub fn new() -> Self {
        Self::seeded(RandomState::new().hash_one(0u8))
    }

    pub fn seeded(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number from `min` up to, but not including, `max`.
    pub fn range(&mut self, min: usize, max: usize) -> usize {
        min + (self.next_u64() % (max - min).max(1) as u64) as usize
    }
}

/// One layer of text: a list of lines, all the same length.
pub type Layer = Vec<Vec<char>>;

pub fn blank_layer(lines: usize, length: usize) -> Layer {
    vec![vec![' '; length]; lines]
}

/// Advances every line of a layer by one tick.
pub fn tick(layer: &mut Layer, rng: &mut Rng) {
    for line in layer {
        mutate_line(line, rng);
    }
}

fn mutate_line(line: &mut [char], rng: &mut Rng) {
    let length = line.len();
    if length == 0 {
        return;
    }

    let replacement: Vec<char> = (0..length)
        .map(|_| CHARS[rng.range(0, CHARS.len())] as char)
        .collect();

    // The limit is drawn again on every pass, as in the C# original. That ends
    // the loop early and sets the pace of the flicker.
    let mut changes = 0;
    while changes < rng.range(0, length) {
        let index = rng.range(0, length);
        line[index] = if rng.range(1, 100) <= 50 {
            ' '
        } else {
            replacement[index]
        };
        changes += 1;
    }

    // Now and then, move the line one character to the right.
    if (10..=20).contains(&rng.range(1, 100)) {
        line.rotate_right(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_keep_their_length_and_alphabet() {
        let mut layer = blank_layer(5, 80);
        let mut rng = Rng::seeded(7);
        for _ in 0..200 {
            tick(&mut layer, &mut rng);
        }
        assert_eq!(layer.len(), 5);
        for line in &layer {
            assert_eq!(line.len(), 80);
            assert!(line.iter().all(|&c| c == ' ' || c.is_ascii_alphanumeric()));
            assert!(line.iter().any(|&c| c != ' '));
        }
    }

    #[test]
    fn only_a_few_characters_change_on_the_first_tick() {
        let mut layer = blank_layer(1000, 100);
        tick(&mut layer, &mut Rng::seeded(11));
        let filled = layer.iter().flatten().filter(|&&c| c != ' ').count();
        let per_line = filled as f64 / 1000.0;
        // About 12 passes, roughly half of which write a character.
        assert!((4.0..9.0).contains(&per_line), "{per_line}");
    }

    #[test]
    fn empty_lines_are_left_alone() {
        let mut layer = blank_layer(2, 0);
        tick(&mut layer, &mut Rng::seeded(1));
        assert!(layer.iter().all(Vec::is_empty));
    }
}
