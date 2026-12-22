//! Pulls the voice to the closest note.

use plugin_sdk::{Effect, voice::{Shifter, semitones}};

const MAJOR: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];

pub struct Autotune {
    sample_rate: f32,
    shifter: Shifter,
    /// The note it's on, where 69 is the A at 440 Hz.
    note: Option<i32>,
    /// How many semitones it's away from the voice.
    moved: f32,
}

/// `key` is 0 for all notes, and 1 to 12 for C to B.
fn closest(sung: f32, key: i32) -> i32 {
    let allowed = |note: &i32| key == 0 || MAJOR.contains(&(note - (key - 1)).rem_euclid(12));
    let near = sung.round() as i32;
    (near - 2..=near + 2).filter(allowed).min_by(|a, b| (*a as f32 - sung).abs().total_cmp(&(*b as f32 - sung).abs())).unwrap_or(near)
}

impl Effect for Autotune {
    fn new(sample_rate: f32) -> Self {
        Self { sample_rate, shifter: Shifter::new(sample_rate), note: None, moved: 0.0 }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[speed, key, pitch] = knobs else { return };
        // From 0.4 seconds to at once.
        let slow = (1.0 - speed / 100.0) * 0.4;
        let pace = if slow > 0.0 { 1.0 - (-1.0 / (slow * self.sample_rate)).exp() } else { 1.0 };
        for sample in samples {
            if let Some(hz) = self.shifter.heard() {
                let sung = 69.0 + 12.0 * (hz / 440.0).log2();
                let new = closest(sung, key.round() as i32);
                // Between two notes it stays where it was, instead of jumping back and forth.
                let away = |note: i32| (note as f32 - sung).abs();
                let note = self.note.filter(|old| away(*old) < away(new) + 0.25 && away(*old) < 2.0).unwrap_or(new);
                self.note = Some(note);
                self.moved += (note as f32 - sung - self.moved) * pace;
            } else {
                self.note = None;
            }
            self.shifter.pitch = semitones(self.moved + pitch);
            *sample = self.shifter.next(*sample);
        }
    }
}

plugin_sdk::export_effect!(Autotune);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Autotune>(&[(0.0, 100.0, 100.0), (0.0, 12.0, 0.0), (-12.0, 12.0, 0.0)]);
    }

    #[test]
    fn it_ends_on_a_note() {
        // A bit above the A at 110 Hz, and a bit below the B flat.
        for (sung, note) in [(112.0, 110.0), (115.0, 116.54), (223.0, 220.0)] {
            let out = play::<Autotune>(&vowel(sung, 48_000.0, 1.0), 48_000.0, &[100.0, 0.0, 0.0]);
            let heard = pitch(&out[9600..], 48_000.0);
            assert!((heard / note - 1.0).abs() < 0.01, "{sung}: {heard}");
        }
    }

    #[test]
    fn a_key_has_only_its_notes() {
        assert_eq!(closest(61.1, 0), 61);
        assert_eq!(closest(61.1, 1), 62, "C major has no C sharp");
        assert_eq!(closest(61.1, 3), 61, "D major does");
        for key in 1..=12 {
            assert_eq!((60..72).filter(|n| closest(*n as f32, key) == *n).count(), 7);
        }
    }
}
