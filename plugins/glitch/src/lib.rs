//! Gets stuck on a short piece now and then, and has too few samples and too few steps.

use plugin_sdk::{Effect, voice::{Delay, Follower, Noise}};

/// Between two pieces, in seconds, so they don't click.
const FADE: f32 = 0.003;

pub struct Glitch {
    sample_rate: f32,
    past: Delay,
    speech: Follower,
    noise: Noise,
    /// How many samples a piece has, where it is in it, and how many times it still comes.
    length: usize,
    at: usize,
    left: u32,
    /// Until it may get stuck again.
    rest: usize,
    /// The sample that's held, and for how much longer.
    held: f32,
    hold: f32,
}

impl Effect for Glitch {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            past: Delay::new(1.0, sample_rate),
            speech: Follower::new(0.005, 0.1, sample_rate),
            noise: Noise::new(),
            length: 1,
            at: 0,
            left: 0,
            rest: (sample_rate * 0.2) as usize,
            held: 0.0,
            hold: 0.0,
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[stutter, crush] = knobs else { return };
        let (stutter, crush) = (stutter / 100.0, crush / 100.0);
        let fade = FADE * self.sample_rate;
        for sample in samples {
            let level = self.speech.next(*sample);
            self.past.push(*sample);
            let mut out = *sample;
            if self.left > 0 {
                // The same piece again, so it's further and further back.
                let again = self.past.read((self.length * (1 + self.at / self.length)) as f32 + 1.0);
                let place = (self.at % self.length) as f32;
                let edge = (place / fade).min((self.length as f32 - place) / fade).min(1.0);
                out = again * edge;
                self.at += 1;
                if self.at.is_multiple_of(self.length) {
                    self.left -= 1;
                }
            } else if self.rest > 0 {
                self.rest -= 1;
            } else if stutter > 0.0 && level > 0.01 {
                let mut chance = || (self.noise.sample() + 1.0) / 2.0;
                let (length, times, rest) = (chance(), chance(), chance());
                self.length = ((0.04 + 0.08 * length) * self.sample_rate) as usize;
                self.left = 1 + (times * (1.0 + 4.0 * stutter)) as u32;
                self.at = 0;
                self.rest = ((0.15 + (1.0 - stutter) * 1.2) * (0.4 + rest) * self.sample_rate) as usize;
            }
            if crush > 0.0 {
                self.hold -= 1.0;
                if self.hold <= 0.0 {
                    // From the full 48000 samples a second down to about 2500, and from 12 bits to 4.
                    self.hold += self.sample_rate / 48_000.0 * (1.0 + crush * crush * 18.0);
                    let steps = (11.0 - 8.0 * crush).exp2();
                    self.held = (out * steps).round() / steps;
                }
                out = self.held;
            }
            *sample = out;
        }
    }
}

plugin_sdk::export_effect!(Glitch);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Glitch>(&[(0.0, 100.0, 30.0), (0.0, 100.0, 25.0)]);
    }

    #[test]
    fn at_zero_it_leaves_the_voice_alone() {
        let voice = vowel(120.0, 48_000.0, 1.0);
        assert_eq!(play::<Glitch>(&voice, 48_000.0, &[0.0, 0.0]), voice);
    }

    #[test]
    fn it_gets_stuck_and_goes_on() {
        // Every sample is different, so repeated ones can be found.
        let sound: Vec<_> = (0..96_000).map(|i| 0.1 + i as f32 / 200_000.0).collect();
        let out = play::<Glitch>(&sound, 48_000.0, &[100.0, 0.0]);
        let now = out.iter().zip(&sound).filter(|(a, b)| a == b).count();
        assert!((15_000..85_000).contains(&now), "{now} of 96000 as they were");
        assert!(out.iter().zip(&sound).all(|(a, b)| *a <= b + 1e-4), "nothing from the future");
    }
}
