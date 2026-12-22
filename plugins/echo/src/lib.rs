//! Repeats the voice, duller each time.

use plugin_sdk::{Effect, voice::{Delay, Filter, Smooth}};

pub struct Echo {
    sample_rate: f32,
    delay: Delay,
    dull: Filter,
    time: Smooth,
}

impl Effect for Echo {
    fn new(sample_rate: f32) -> Self {
        Self { sample_rate, delay: Delay::new(1.0, sample_rate), dull: Filter::default(), time: Smooth::new(0.15, sample_rate) }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[time, repeats, mix] = knobs else { return };
        self.dull.set(3500.0, 0.7, self.sample_rate);
        for sample in samples {
            let ago = self.time.next(time / 1000.0) * self.sample_rate;
            let echo = self.dull.low(self.delay.read(ago));
            self.delay.push(*sample + echo * repeats / 100.0);
            *sample += echo * mix / 100.0;
        }
    }
}

plugin_sdk::export_effect!(Echo);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Echo>(&[(50.0, 900.0, 320.0), (0.0, 90.0, 45.0), (0.0, 100.0, 45.0)]);
    }

    #[test]
    fn it_repeats_on_time() {
        let mut sound = vec![0.0; 48_000];
        sound[..200].fill(0.5);
        let out = play::<Echo>(&sound, 48_000.0, &[200.0, 50.0, 100.0]);
        let at = |ms: usize| loudness(&out[ms * 48..ms * 48 + 240]);
        assert!(at(200) > 0.2 && at(400) > 0.1 && at(600) > 0.05, "{} {} {}", at(200), at(400), at(600));
        assert!(at(100) < 1e-3 && at(300) < at(200) * 0.05);
    }

    #[test]
    fn no_mix_leaves_the_voice_alone() {
        let voice = vowel(120.0, 48_000.0, 0.2);
        assert_eq!(play::<Echo>(&voice, 48_000.0, &[320.0, 45.0, 0.0]), voice);
    }
}
