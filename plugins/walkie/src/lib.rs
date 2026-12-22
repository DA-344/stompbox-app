//! A cheap radio: a narrow sound, static while someone speaks, and a "kshh" when they let go of the button.

use plugin_sdk::{Effect, voice::{Filter, Follower, Noise}};

pub struct Walkie {
    sample_rate: f32,
    lows: [Filter; 2],
    highs: [Filter; 2],
    speech: Follower,
    noise: Noise,
    /// Whether the button is down, and how much is left of the "kshh".
    talking: bool,
    tail: f32,
    /// A pop that's going on.
    pop: f32,
}

impl Effect for Walkie {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            lows: Default::default(),
            highs: Default::default(),
            speech: Follower::new(0.004, 0.12, sample_rate),
            noise: Noise::new(),
            talking: false,
            tail: 0.0,
            pop: 0.0,
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[crackle, drive] = knobs else { return };
        let (crackle, drive) = (crackle / 100.0, drive / 100.0);
        self.lows.iter_mut().for_each(|f| f.set(420.0, 0.8, self.sample_rate));
        self.highs.iter_mut().for_each(|f| f.set(2700.0, 0.9, self.sample_rate));
        let fade = 1.0 / (0.14 * self.sample_rate);
        for sample in samples {
            let level = self.speech.next(*sample);
            if level > 0.02 {
                self.talking = true;
            } else if self.talking && level < 0.006 {
                self.talking = false;
                self.tail = 1.0;
            }
            let hiss = self.noise.sample();
            // About 15 pops a second.
            if self.talking && self.noise.sample() > 1.0 - 30.0 / self.sample_rate {
                self.pop = self.noise.sample();
            }
            self.pop *= 0.985;
            let open = if self.talking { 0.05 } else { self.tail * 0.16 };
            self.tail = (self.tail - fade).max(0.0);
            let thin = self.lows.iter_mut().fold(*sample, |s, f| f.high(s));
            let gain = 2.0 + drive * 10.0;
            let radio = (thin * gain).tanh() / gain.powf(0.75) * 1.3;
            let sound = radio + (hiss * open + self.pop * 0.25) * crackle;
            *sample = self.highs.iter_mut().fold(sound, |s, f| f.low(s));
        }
    }
}

plugin_sdk::export_effect!(Walkie);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Walkie>(&[(0.0, 100.0, 35.0), (0.0, 100.0, 50.0)]);
    }

    #[test]
    fn letting_go_of_the_button_can_be_heard() {
        let mut sound = vowel(130.0, 48_000.0, 0.5);
        sound.extend([0.0; 48_000]);
        let after = |crackle| {
            let out = play::<Walkie>(&sound, 48_000.0, &[crackle, 50.0]);
            out[30_000..].chunks(2400).map(loudness).fold(0.0, f32::max)
        };
        assert!(after(100.0) > 0.01);
        assert!(after(0.0) < 1e-3);
    }

    #[test]
    fn lows_and_highs_are_gone() {
        let mut noise = Noise::new();
        let sound: Vec<_> = (0..48_000).map(|_| noise.sample() * 0.3).collect();
        let out = play::<Walkie>(&sound, 48_000.0, &[0.0, 0.0]);
        let middle = around(&out, 1200.0, 48_000.0);
        assert!(middle > around(&out, 120.0, 48_000.0) * 8.0 && middle > around(&out, 9000.0, 48_000.0) * 4.0);
    }
}
