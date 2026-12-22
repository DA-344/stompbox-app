//! A small horn: hardly any lows or highs, a ringing middle, and far too much volume.

use plugin_sdk::{Effect, voice::{Filter, Follower}};

pub struct Megaphone {
    sample_rate: f32,
    lows: [Filter; 2],
    honk: Filter,
    highs: [Filter; 2],
    level: Follower,
}

impl Effect for Megaphone {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            lows: Default::default(),
            honk: Filter::default(),
            highs: Default::default(),
            level: Follower::new(0.005, 0.15, sample_rate),
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[drive, honk] = knobs else { return };
        let (drive, honk) = (drive / 100.0, honk / 100.0);
        self.lows.iter_mut().for_each(|f| f.set(480.0, 0.8, self.sample_rate));
        self.highs.iter_mut().for_each(|f| f.set(3600.0, 0.8, self.sample_rate));
        self.honk.set(1500.0, 2.0 + honk * 3.0, self.sample_rate);
        for sample in samples {
            let thin = self.lows.iter_mut().fold(*sample, |s, f| f.high(s));
            let horn = thin + self.honk.band(thin) * honk * 3.0;
            // Compared with how loud it is, so it's just as broken for quiet voices.
            let level = self.level.next(horn).max(1e-4);
            let limit = level * (1.6 - drive * 1.35);
            let broken = horn.clamp(-limit, limit) * (1.0 + drive * 2.6) * 1.25 / (1.0 + honk * 1.6);
            *sample = self.highs.iter_mut().fold(broken, |s, f| f.low(s)).clamp(-1.0, 1.0);
        }
    }
}

plugin_sdk::export_effect!(Megaphone);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Megaphone>(&[(0.0, 100.0, 75.0), (0.0, 100.0, 50.0)]);
    }

    #[test]
    fn only_the_middle_is_left() {
        let mut noise = plugin_sdk::voice::Noise::new();
        let sound: Vec<_> = (0..48_000).map(|_| noise.sample() * 0.3).collect();
        let out = play::<Megaphone>(&sound, 48_000.0, &[20.0, 50.0]);
        let middle = around(&out, 1500.0, 48_000.0);
        assert!(middle > around(&out, 120.0, 48_000.0) * 8.0 && middle > around(&out, 9000.0, 48_000.0) * 3.0);
    }
}
