//! The sound of data coming in: a rapid stream of high pitched beeps.

use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const RATE: u32 = 22_050;
/// The pitch of every beep, in hertz.
const PITCH: f32 = 3500.0;
/// How loud, from 0 to 1.
const VOLUME: f32 = 0.09;
/// How long a beep lasts, and the quiet after it, in seconds.
const BEEP: f32 = 0.016;
const GAP: f32 = 0.014;
/// How long the stream lasts, in seconds.
pub const SECONDS: f32 = 0.9375;

/// The sound being played, which must stay put until it is over.
static PLAYING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// Starts the beeps, stopping whatever was playing.
pub fn incoming() {
    let wave = wave(&samples());
    let mut playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: A null sound stops playback. The sound that follows stays in `PLAYING`, which is not
    // changed again until this call stops it.
    unsafe {
        PlaySoundW(null(), null_mut(), 0);
        *playing = wave;
        PlaySoundW(
            playing.as_ptr().cast(),
            null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

/// Silences the beeps.
pub fn stop() {
    let _playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: A null sound stops playback.
    unsafe { PlaySoundW(null(), null_mut(), 0) };
}

/// Soft beeps of one pitch, one after another, swelling and fading, as 16 bit samples.
fn samples() -> Vec<i16> {
    let rate = RATE as f32;
    let (beep, period) = ((BEEP * rate) as usize, ((BEEP + GAP) * rate) as usize);
    let ramp = 0.004 * rate;
    (0..(SECONDS * rate) as usize)
        .map(|time| {
            let i = time % period;
            if i >= beep {
                return 0;
            }
            // Quiet at first, loudest in the middle, quiet again.
            let swell = (std::f32::consts::PI * time as f32 / (SECONDS * rate))
                .sin()
                .powi(2);
            let edge = (i as f32 / ramp).min((beep - i) as f32 / ramp).min(1.0);
            let phase = std::f32::consts::TAU * PITCH * i as f32 / rate;
            (phase.sin() * edge * swell * VOLUME * f32::from(i16::MAX)) as i16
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

    #[test]
    fn is_a_swell_of_beeps() {
        let beeps = samples();
        assert_eq!(beeps.len(), (SECONDS * RATE as f32) as usize);
        let peak = beeps.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!(peak > 1500 && peak < 6000, "{peak}");
        let loudest = |part: &[i16]| part.iter().map(|s| s.unsigned_abs()).max().unwrap();
        let third = beeps.len() / 3;
        assert!(loudest(&beeps[..third / 4]) < loudest(&beeps[third..2 * third]) / 4);
        assert!(loudest(&beeps[beeps.len() - third / 4..]) < loudest(&beeps[third..2 * third]) / 4);
        assert!(beeps.windows(100).any(|w| w.iter().all(|&s| s == 0)));
    }

    /// Plays the beeps aloud: `cargo test plays_the_beeps -- --ignored`.
    #[test]
    #[ignore = "makes a noise"]
    fn plays_the_beeps() {
        incoming();
        std::thread::sleep(std::time::Duration::from_secs_f32(SECONDS + 0.5));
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
