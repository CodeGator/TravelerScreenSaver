//! The sound of data coming in: a rapid stream of high pitched beeps, a different one for each
//! kind of message.

use crate::messages::Level;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const RATE: u32 = 22_050;
/// How loud, from 0 to 1.
const VOLUME: f32 = 0.09;

/// How one kind of message sounds.
struct Tone {
    /// The pitches of the beeps, in hertz, taken in turn.
    pitches: &'static [f32],
    /// How long a beep lasts, and the quiet after it, in seconds.
    beep: f32,
    gap: f32,
    /// Evens out how loud it seems, as low pitches seem quieter.
    gain: f32,
}

impl Tone {
    fn of(level: Level) -> Self {
        match level {
            // Rapid and high, on one pitch.
            Level::Message => Self {
                pitches: &[3500.0],
                beep: 0.016,
                gap: 0.014,
                gain: 1.0,
            },
            // A little slower, warbling between two pitches.
            Level::Alert => Self {
                pitches: &[2800.0, 4200.0],
                beep: 0.022,
                gap: 0.018,
                gain: 1.05,
            },
            // Slow, low and heavy.
            Level::Critical => Self {
                pitches: &[2000.0],
                beep: 0.048,
                gap: 0.042,
                gain: 1.2,
            },
        }
    }
}

/// How long the stream lasts, in seconds.
pub const SECONDS: f32 = 0.9375;

/// The sound of each kind of message, made once. Windows plays from these while a sound is going
/// on, so they are never changed or freed.
static WAVES: OnceLock<[Vec<u8>; 3]> = OnceLock::new();

fn sound_of(level: Level) -> &'static [u8] {
    let waves = WAVES.get_or_init(|| {
        [Level::Message, Level::Alert, Level::Critical]
            .map(|level| wave(&samples(&Tone::of(level))))
    });
    match level {
        Level::Message => &waves[0],
        Level::Alert => &waves[1],
        Level::Critical => &waves[2],
    }
}

/// Starts the beeps for a kind of message, stopping whatever was playing.
pub fn incoming(level: Level) {
    let wave = sound_of(level);
    // SAFETY: A null sound stops playback. The sound that follows is `'static` and never changed,
    // so it outlasts the playback that reads it.
    unsafe {
        PlaySoundW(null(), null_mut(), 0);
        PlaySoundW(
            wave.as_ptr().cast(),
            null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// Silences the beeps.
pub fn stop() {
    // SAFETY: A null sound stops playback.
    unsafe { PlaySoundW(null(), null_mut(), 0) };
}

/// Soft beeps, one after another, swelling and fading, as 16 bit samples.
fn samples(tone: &Tone) -> Vec<i16> {
    let rate = RATE as f32;
    let (beep, period) = (
        (tone.beep * rate) as usize,
        ((tone.beep + tone.gap) * rate) as usize,
    );
    let ramp = 0.004 * rate;
    (0..(SECONDS * rate) as usize)
        .map(|time| {
            let i = time % period;
            if i >= beep {
                return 0;
            }
            let pitch = tone.pitches[time / period % tone.pitches.len()];
            // Quiet at first, loudest in the middle, quiet again.
            let swell = (std::f32::consts::PI * time as f32 / (SECONDS * rate))
                .sin()
                .powi(2);
            let edge = (i as f32 / ramp).min((beep - i) as f32 / ramp).min(1.0);
            let phase = std::f32::consts::TAU * pitch * i as f32 / rate;
            let volume = VOLUME * tone.gain;
            (phase.sin() * edge * swell * volume * f32::from(i16::MAX)) as i16
        })
        .collect()
}

/// The samples as a WAV file, mono.
fn wave(samples: &[i16]) -> Vec<u8> {
    let bytes = (samples.len() * 2) as u32;
    let mut file = Vec::with_capacity(44 + bytes as usize);
    file.extend_from_slice(b"RIFF");
    file.extend_from_slice(&(36 + bytes).to_le_bytes());
    file.extend_from_slice(b"WAVEfmt ");
    file.extend_from_slice(&16u32.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes()); // PCM
    file.extend_from_slice(&1u16.to_le_bytes()); // mono
    file.extend_from_slice(&RATE.to_le_bytes());
    file.extend_from_slice(&(RATE * 2).to_le_bytes());
    file.extend_from_slice(&2u16.to_le_bytes());
    file.extend_from_slice(&16u16.to_le_bytes());
    file.extend_from_slice(b"data");
    file.extend_from_slice(&bytes.to_le_bytes());
    for sample in samples {
        file.extend_from_slice(&sample.to_le_bytes());
    }
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEVELS: [Level; 3] = [Level::Message, Level::Alert, Level::Critical];

    fn loudness(beeps: &[i16]) -> f32 {
        let sum: f32 = beeps.iter().map(|&s| f32::from(s).powi(2)).sum();
        (sum / beeps.len() as f32).sqrt()
    }

    #[test]
    fn each_is_a_swell_of_beeps() {
        for level in LEVELS {
            let beeps = samples(&Tone::of(level));
            assert_eq!(beeps.len(), (SECONDS * RATE as f32) as usize);
            let peak = beeps.iter().map(|s| s.unsigned_abs()).max().unwrap();
            assert!(peak > 1500 && peak < 8000, "{level:?} {peak}");
            let loudest = |part: &[i16]| part.iter().map(|s| s.unsigned_abs()).max().unwrap();
            let third = beeps.len() / 3;
            assert!(loudest(&beeps[..third / 4]) < loudest(&beeps[third..2 * third]) / 4);
            assert!(
                loudest(&beeps[beeps.len() - third / 4..]) < loudest(&beeps[third..2 * third]) / 4
            );
            assert!(beeps.windows(100).any(|w| w.iter().all(|&s| s == 0)));
        }
    }

    #[test]
    fn they_differ_but_are_about_as_loud() {
        let sounds = LEVELS.map(|level| samples(&Tone::of(level)));
        for (i, a) in sounds.iter().enumerate() {
            for b in &sounds[i + 1..] {
                assert_ne!(a, b);
                let ratio = loudness(a) / loudness(b);
                assert!((0.7..1.5).contains(&ratio), "{ratio}");
            }
        }
    }

    /// Plays the beeps aloud: `cargo test plays_the_beeps -- --ignored`.
    #[test]
    #[ignore = "makes a noise"]
    fn plays_the_beeps() {
        for level in LEVELS {
            incoming(level);
            std::thread::sleep(std::time::Duration::from_secs_f32(SECONDS + 0.7));
        }
        stop();
    }

    #[test]
    fn makes_a_wave_file() {
        let file = wave(&[1, 2, 3]);
        assert_eq!(&file[..4], b"RIFF");
        assert_eq!(&file[8..16], b"WAVEfmt ");
        assert_eq!(file.len(), 44 + 6);
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()), 42);
    }
}
