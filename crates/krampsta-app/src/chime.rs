//! The short sound that says a session needs the person (Settings › Sounds, `krampsta-ui`'s
//! `attention.rs`): two soft notes, a fourth apart, made here rather than read from a file.
//! Rune plays it (`AudioClipPlayer`); the output opens the first time it sounds, so a session
//! that never chimes never touches the audio device.

use std::cell::OnceCell;

use rune::{AudioClip, AudioClipPlayer};

const RATE: u32 = 48_000;

/// The notes: start and length in seconds, frequency in Hz.
const NOTES: [(f32, f32, f32); 2] = [(0.0, 0.18, 659.25), (0.11, 0.42, 880.0)];

/// How loud, 0 to 1: a cue, not an alarm.
const LOUDNESS: f32 = 0.18;

/// The sound, ready to play again and again.
#[derive(Default)]
pub struct Chime {
    /// None once it failed to open: it stays quiet rather than retrying on every run.
    player: OnceCell<Option<AudioClipPlayer>>,
}

impl Chime {
    pub fn play(&self) {
        let player = self.player.get_or_init(|| match open() {
            Ok(player) => Some(player),
            Err(why) => {
                eprintln!("krampsta: sounds are off ({why})");
                None
            }
        });
        if let Some(player) = player {
            // From the start, also when the last one is still sounding.
            player.seek_frame(0);
            player.play();
        }
    }
}

fn open() -> Result<AudioClipPlayer, String> {
    let clip = AudioClip::from_pcm_f32(RATE, 1, samples()).map_err(|e| e.to_string())?;
    AudioClipPlayer::open(clip).map_err(|e| e.to_string())
}

/// The notes as mono samples: each starts at once (a 5 ms ramp, so it doesn't click) and fades
/// away exponentially.
fn samples() -> Vec<f32> {
    let end = NOTES.iter().map(|(start, len, _)| start + len).fold(0.0, f32::max);
    let frames = (end * RATE as f32).ceil() as usize;
    let mut out = vec![0.0; frames];
    for (start, len, hz) in NOTES {
        let first = (start * RATE as f32) as usize;
        let count = (len * RATE as f32) as usize;
        for (i, sample) in out.iter_mut().skip(first).take(count).enumerate() {
            let t = i as f32 / RATE as f32;
            let attack = (t / 0.005).min(1.0);
            let decay = (-t * 9.0 / len).exp();
            *sample += (std::f32::consts::TAU * hz * t).sin() * attack * decay * LOUDNESS;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chime_is_short_quiet_and_starts_and_ends_near_silence() {
        let s = samples();
        assert!(s.len() < RATE as usize, "under a second");
        assert!(s.iter().all(|x| x.abs() <= 2.0 * LOUDNESS), "never loud");
        assert!(s[0].abs() < 1e-3 && s[s.len() - 1].abs() < 1e-2, "no click at either end");
    }
}
