//! The pitch goes up, and the throat gets smaller along with it, as gas does.

use plugin_sdk::{Effect, voice::{Shifter, semitones}};

pub struct Helium(Shifter);

impl Effect for Helium {
    fn new(sample_rate: f32) -> Self {
        Self(Shifter::new(sample_rate))
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[pitch, mix] = knobs else { return };
        self.0.pitch = semitones(pitch);
        self.0.formant = semitones(pitch * 0.6);
        for sample in samples {
            *sample += (self.0.next(*sample) - *sample) * mix / 100.0;
        }
    }
}

plugin_sdk::export_effect!(Helium);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Helium>(&[(1.0, 12.0, 6.0), (0.0, 100.0, 100.0)]);
    }

    #[test]
    fn the_voice_goes_up() {
        let out = play::<Helium>(&vowel(120.0, 48_000.0, 1.0), 48_000.0, &[12.0, 100.0]);
        assert!((pitch(&out[9600..], 48_000.0) / 240.0 - 1.0).abs() < 0.02);
    }

    #[test]
    fn no_mix_leaves_the_voice_alone() {
        let voice = vowel(120.0, 48_000.0, 0.2);
        assert_eq!(play::<Helium>(&voice, 48_000.0, &[6.0, 0.0]), voice);
    }
}
