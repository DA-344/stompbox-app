//! A muffled voice that sways, with bubbles while someone speaks.

use plugin_sdk::{Effect, voice::{Delay, Filter, Follower, Noise, Turn}};

pub struct Underwater {
    sample_rate: f32,
    water: Delay,
    sway: Turn,
    muffle: [Filter; 2],
    speech: Follower,
    noise: Noise,
    /// Each one's age from 0 to 1, how high it starts, and its wave.
    bubbles: [(f32, f32, Turn); 4],
}

impl Effect for Underwater {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            water: Delay::new(0.03, sample_rate),
            sway: Turn::default(),
            muffle: Default::default(),
            speech: Follower::new(0.01, 0.25, sample_rate),
            noise: Noise::new(),
            bubbles: std::array::from_fn(|_| (1.0, 0.0, Turn::default())),
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[depth, bubbles] = knobs else { return };
        let (rate, depth) = (self.sample_rate, depth / 100.0);
        self.muffle.iter_mut().for_each(|f| f.set(4500.0 * (0.09_f32).powf(depth), 0.9, rate));
        for sample in samples {
            let level = self.speech.next(*sample);
            self.water.push(*sample);
            let sway = self.sway.sine(2.3, rate);
            let voice = self.water.read((0.008 + 0.004 * depth * sway) * rate);
            // What the water swallows makes it quieter too.
            let mut out = self.muffle.iter_mut().fold(voice, |s, f| f.low(s)) * (1.0 + 0.3 * depth);
            // About 9 a second.
            if level > 0.01 && self.noise.sample() > 1.0 - 18.0 / rate
                && let Some(free) = self.bubbles.iter_mut().find(|b| b.0 >= 1.0)
            {
                *free = (0.0, 350.0 + 350.0 * (self.noise.sample() + 1.0), Turn::default());
            }
            for (age, from, wave) in &mut self.bubbles {
                if *age < 1.0 {
                    // Smaller bubbles sound higher, and they shrink.
                    let shape = (*age * std::f32::consts::PI).sin().powi(2);
                    out += wave.sine(*from * (1.0 + *age * 1.6), rate) * shape * level * bubbles / 100.0;
                    *age += 1.0 / (0.07 * rate);
                }
            }
            *sample = out;
        }
    }
}

plugin_sdk::export_effect!(Underwater);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Underwater>(&[(0.0, 100.0, 30.0), (0.0, 100.0, 35.0)]);
    }

    #[test]
    fn deeper_is_more_muffled() {
        let mut noise = Noise::new();
        let sound: Vec<_> = (0..48_000).map(|_| noise.sample() * 0.3).collect();
        let highs = |depth| around(&play::<Underwater>(&sound, 48_000.0, &[depth, 0.0]), 3000.0, 48_000.0);
        assert!(highs(100.0) < highs(50.0) * 0.5 && highs(50.0) < highs(0.0) * 0.5);
    }

    #[test]
    fn bubbles_come_with_the_voice() {
        let voice = vowel(130.0, 48_000.0, 1.0);
        let [with, without] = [100.0, 0.0].map(|bubbles| play::<Underwater>(&voice, 48_000.0, &[100.0, bubbles]));
        let only: Vec<_> = with.iter().zip(&without).map(|(a, b)| a - b).collect();
        assert!(loudness(&only) > 0.005);
    }
}
