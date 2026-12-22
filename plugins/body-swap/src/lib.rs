//! Changes the pitch and the size of the throat, each on its own.

use plugin_sdk::{Effect, voice::{Shifter, semitones}};

pub struct BodySwap(Shifter);

impl Effect for BodySwap {
    fn new(sample_rate: f32) -> Self {
        Self(Shifter::new(sample_rate))
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[pitch, size] = knobs else { return };
        self.0.pitch = semitones(pitch);
        self.0.formant = 100.0 / size.max(1.0);
        samples.iter_mut().for_each(|s| *s = self.0.next(*s));
    }
}

plugin_sdk::export_effect!(BodySwap);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<BodySwap>(&[(-12.0, 12.0, 5.0), (65.0, 150.0, 85.0)]);
    }

    #[test]
    fn the_pitch_and_the_size_are_separate() {
        let voice = vowel(120.0, 48_000.0, 1.0);
        let higher = play::<BodySwap>(&voice, 48_000.0, &[7.0, 100.0]);
        assert!((pitch(&higher[9600..], 48_000.0) / 179.8 - 1.0).abs() < 0.02);
        let smaller = play::<BodySwap>(&voice, 48_000.0, &[0.0, 67.0]);
        assert!((pitch(&smaller[9600..], 48_000.0) / 120.0 - 1.0).abs() < 0.02);
        assert!(around(&smaller[9600..], 1045.0, 48_000.0) > around(&smaller[9600..], 650.0, 48_000.0) * 1.3);
    }
}
