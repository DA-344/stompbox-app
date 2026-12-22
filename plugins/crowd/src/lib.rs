//! Copies of the voice, each a bit different.

use plugin_sdk::{Effect, voice::{Delay, Shifter, Turn, semitones}};

/// How far each one is from the voice when they're furthest apart: pitch and throat in semitones, seconds, and wobbles a second.
const OTHERS: [(f32, f32, f32, f32); 5] =
    [(-3.0, -1.5, 0.018, 0.31), (2.5, 1.5, 0.031, 0.43), (-5.5, -3.0, 0.047, 0.23), (5.0, 2.5, 0.056, 0.37), (-1.2, 0.8, 0.069, 0.51)];

struct Person {
    voice: Shifter,
    late: Delay,
    drift: Turn,
}

pub struct Crowd {
    sample_rate: f32,
    others: [Person; 5],
}

impl Effect for Crowd {
    fn new(sample_rate: f32) -> Self {
        let person = |_| Person { voice: Shifter::new(sample_rate), late: Delay::new(0.1, sample_rate), drift: Turn::default() };
        Self { sample_rate, others: std::array::from_fn(person) }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[people, spread] = knobs else { return };
        let spread = 0.1 + 0.9 * spread / 100.0;
        for sample in samples {
            let (mut all, mut count) = (*sample, 1.0);
            for (i, (person, (pitch, throat, late, wobbles))) in self.others.iter_mut().zip(OTHERS).enumerate() {
                // The last one can be half here.
                let here = (people - 1.0 - i as f32).clamp(0.0, 1.0);
                if here == 0.0 {
                    continue;
                }
                let drift = person.drift.sine(wobbles, self.sample_rate);
                person.voice.pitch = semitones((pitch + drift * 0.5) * spread);
                person.voice.formant = semitones(throat * spread);
                person.late.push(person.voice.next(*sample));
                all += person.late.read((late * spread + 0.002 * (1.0 + drift)) * self.sample_rate) * here * 0.9;
                count += here * 0.8;
            }
            *sample = all / count.sqrt();
        }
    }
}

plugin_sdk::export_effect!(Crowd);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Crowd>(&[(1.0, 6.0, 4.0), (0.0, 100.0, 45.0)]);
    }

    #[test]
    fn one_person_is_only_you() {
        let voice = vowel(120.0, 48_000.0, 0.2);
        assert_eq!(play::<Crowd>(&voice, 48_000.0, &[1.0, 50.0]), voice);
    }

    #[test]
    fn the_others_have_their_own_pitch() {
        let voice = vowel(120.0, 48_000.0, 1.0);
        let out = play::<Crowd>(&voice, 48_000.0, &[2.0, 100.0]);
        // Three semitones below.
        assert!(around(&out[9600..], 101.0, 48_000.0) > around(&voice[9600..], 101.0, 48_000.0) * 1.2);
    }
}
