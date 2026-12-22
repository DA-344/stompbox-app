//! A steady buzz in the shape of the voice.

use plugin_sdk::{Effect, voice::{Filter, Noise, Turn, Vocoder}};

/// A fifth, an octave, and a third above that.
const CHORD: [f32; 3] = [1.498, 2.0, 2.52];

pub struct Cyborg {
    sample_rate: f32,
    vocoder: Vocoder,
    root: Turn,
    chord: [Turn; 3],
    noise: Noise,
    hiss: Filter,
}

impl Effect for Cyborg {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            vocoder: Vocoder::new(sample_rate),
            root: Turn::default(),
            chord: Default::default(),
            noise: Noise::new(),
            hiss: Filter::default(),
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[note, chord, human] = knobs else { return };
        let (chord, human) = (chord / 100.0, human / 100.0);
        self.hiss.set(4000.0, 0.7, self.sample_rate);
        for sample in samples {
            let above: f32 = self.chord.iter_mut().zip(CHORD).map(|(turn, times)| turn.saw(note * times, self.sample_rate)).sum();
            // Some hiss, or there would be no "s".
            let sound = self.root.saw(note, self.sample_rate) + above * chord * 0.6 + self.noise.sample() * 0.12;
            let machine = self.vocoder.next(*sample, sound) * 8.0 / (1.0 + chord * 0.4) + self.hiss.high(*sample) * 0.4;
            *sample = machine + (*sample - machine) * human;
        }
    }
}

plugin_sdk::export_effect!(Cyborg);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Cyborg>(&[(50.0, 300.0, 110.0), (0.0, 100.0, 35.0), (0.0, 100.0, 0.0)]);
    }

    #[test]
    fn it_speaks_on_its_own_note() {
        for sung in [120.0, 210.0] {
            let out = play::<Cyborg>(&vowel(sung, 48_000.0, 1.0), 48_000.0, &[90.0, 0.0, 0.0]);
            let heard = pitch(&out[9600..], 48_000.0);
            assert!((heard / 90.0 - 1.0).abs() < 0.03, "{sung}: {heard}");
        }
    }

    #[test]
    fn fully_human_is_only_the_voice() {
        let voice = vowel(120.0, 48_000.0, 0.2);
        let out = play::<Cyborg>(&voice, 48_000.0, &[90.0, 50.0, 100.0]);
        assert!(voice.iter().zip(&out).all(|(a, b)| (a - b).abs() < 1e-5));
    }
}
