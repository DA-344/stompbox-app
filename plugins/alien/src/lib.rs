//! A small throat with a wobbling pitch, and a second tone around every tone of the voice.

use plugin_sdk::{Effect, voice::{Shifter, Turn, semitones}};

pub struct Alien {
    sample_rate: f32,
    shifter: Shifter,
    wobble: Turn,
    buzz: Turn,
}

impl Effect for Alien {
    fn new(sample_rate: f32) -> Self {
        Self { sample_rate, shifter: Shifter::new(sample_rate), wobble: Turn::default(), buzz: Turn::default() }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[wobble, buzz, pitch] = knobs else { return };
        self.shifter.formant = 1.2;
        for sample in samples {
            let swing = self.wobble.sine(6.5, self.sample_rate) * wobble / 100.0 * 4.0;
            self.shifter.pitch = semitones(pitch + swing);
            let voice = self.shifter.next(*sample);
            let metal = voice * self.buzz.sine(430.0, self.sample_rate) * 1.4;
            *sample = voice + (metal - voice) * buzz / 100.0 * 0.8;
        }
    }
}

plugin_sdk::export_effect!(Alien);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Alien>(&[(0.0, 100.0, 25.0), (0.0, 100.0, 30.0), (-12.0, 12.0, 3.0)]);
    }

    #[test]
    fn it_wobbles() {
        let voice = vowel(150.0, 48_000.0, 1.0);
        let reach = |wobble| {
            let out = play::<Alien>(&voice, 48_000.0, &[wobble, 0.0, 0.0]);
            let parts: Vec<_> = out[9600..].chunks(3600).map(|part| pitch(part, 48_000.0)).filter(|hz| *hz > 0.0).collect();
            parts.iter().fold(0.0, |a: f32, b| a.max(*b)) / parts.iter().fold(f32::MAX, |a, b| a.min(*b))
        };
        assert!(reach(0.0) < 1.05, "{}", reach(0.0));
        assert!(reach(100.0) > 1.15, "{}", reach(100.0));
    }
}
