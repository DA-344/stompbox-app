//! The voice goes down in a bigger throat, with a rough copy an octave below it that comes a little later.

use plugin_sdk::{Effect, voice::{Delay, Filter, Shifter, semitones}};

/// How late the copy is, in seconds.
const LATE: f32 = 0.022;

pub struct Demon {
    sample_rate: f32,
    voice: Shifter,
    below: Shifter,
    late: Delay,
    rumble: Filter,
}

impl Effect for Demon {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            voice: Shifter::new(sample_rate),
            below: Shifter::new(sample_rate),
            late: Delay::new(LATE, sample_rate),
            rumble: Filter::default(),
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[depth, layer] = knobs else { return };
        let layer = layer / 100.0;
        self.voice.pitch = semitones(-depth);
        self.voice.formant = semitones(-depth * 0.35);
        self.below.pitch = semitones(-(depth + 12.0).min(20.0));
        self.below.formant = semitones(-(depth * 0.45 + 1.0));
        self.rumble.set(1800.0, 0.7, self.sample_rate);
        for sample in samples {
            self.late.push(self.below.next(*sample));
            let below = (self.late.read(LATE * self.sample_rate) * 3.0).tanh() * 0.6;
            *sample = (self.voice.next(*sample) + self.rumble.low(below) * layer) / (1.0 + layer * 0.3);
        }
    }
}

plugin_sdk::export_effect!(Demon);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Demon>(&[(1.0, 12.0, 5.0), (0.0, 100.0, 60.0)]);
    }

    #[test]
    fn the_voice_goes_down() {
        let out = play::<Demon>(&vowel(160.0, 48_000.0, 1.0), 48_000.0, &[5.0, 0.0]);
        assert!((pitch(&out[9600..], 48_000.0) / 119.9 - 1.0).abs() < 0.02);
    }

    #[test]
    fn the_layer_adds_something_lower() {
        let voice = vowel(200.0, 48_000.0, 1.0);
        let low = |layer| around(&play::<Demon>(&voice, 48_000.0, &[5.0, layer])[9600..], 75.0, 48_000.0);
        assert!(low(100.0) > low(0.0) * 2.0);
    }
}
