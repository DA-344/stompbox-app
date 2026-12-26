//! Brings any voice close to Bruno's: just as high, from a throat as big, and with the same balance of low and high tones.
//! It listens to who speaks and works out the difference, so it fits low and high voices.

use plugin_sdk::{Effect, voice::{Filter, Follower, Shifter, semitones}};

/// How high Bruno usually speaks, in Hz.
const HIGH: f32 = 143.0;
/// How strong that voice is around some frequencies: Hz, and dB compared to all of them together.
const TONE: [(f32, f32); 6] = [(150.0, -10.5), (300.0, -5.6), (600.0, -4.1), (1200.0, -8.0), (2400.0, -11.5), (4800.0, -17.4)];
/// How wide those are, and how many dB one changes at most.
const WIDTH: f32 = 1.4;
const MOST: f32 = 9.0;
/// How often it looks at the voice, in seconds, and how many seconds it remembers.
const LOOK: f32 = 0.01;
const MEMORY: f32 = 10.0;

pub struct Bruno {
    shifter: Shifter,
    /// Samples until the next look, and how many there are between two.
    wait: usize,
    every: usize,
    /// Seconds of voice heard so far.
    heard: f32,
    /// How many octaves above Bruno the voice usually is.
    above: f32,
    hears: [Filter; TONE.len()],
    speaks: [Filter; TONE.len()],
    /// How strong the voice is in each band, since the last look and usually.
    sums: [f32; TONE.len()],
    power: [f32; TONE.len()],
    /// What's added of each band. 0 leaves it alone.
    gains: [f32; TONE.len()],
    before: Follower,
    after: Follower,
}

impl Bruno {
    fn look(&mut self, loud: f32, tone: f32) {
        // Only what has a pitch, so breath and noise in the room don't count.
        if let Some(hz) = self.shifter.heard().filter(|_| loud > 0.003) {
            self.heard = (self.heard + LOOK).min(MEMORY);
            let pace = LOOK / self.heard;
            self.above += ((hz / HIGH).log2() - self.above) * pace;
            for (power, sum) in self.power.iter_mut().zip(self.sums) {
                *power += (sum / self.every as f32 - *power) * pace;
            }
        }
        self.sums = [0.0; TONE.len()];

        let all = self.power.iter().sum::<f32>() + 1e-12;
        // Little by little at the start, because the first word says little about a voice.
        let sure = ((self.heard - 0.3) / 2.0).clamp(0.0, 1.0);
        for ((gain, power), (_, wanted)) in self.gains.iter_mut().zip(self.power).zip(TONE) {
            let off = (wanted - 10.0 * (power / all + 1e-6).log10()).clamp(-MOST, MOST);
            // Less than all of it, because the bands overlap.
            let to = 10.0_f32.powf(off * sure * tone * 0.7 / 20.0) - 1.0;
            *gain += (to - *gain) * 0.05;
        }
    }
}

impl Effect for Bruno {
    fn new(sample_rate: f32) -> Self {
        let bands = || {
            TONE.map(|(hz, _)| {
                let mut filter = Filter::default();
                filter.set(hz, WIDTH, sample_rate);
                filter
            })
        };
        Self {
            shifter: Shifter::new(sample_rate),
            wait: 0,
            every: (sample_rate * LOOK) as usize,
            heard: 0.3,
            above: 0.0,
            hears: bands(),
            speaks: bands(),
            sums: [0.0; TONE.len()],
            power: [0.0; TONE.len()],
            gains: [0.0; TONE.len()],
            before: Follower::new(0.1, 0.5, sample_rate),
            after: Follower::new(0.1, 0.5, sample_rate),
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[closeness, pitch, throat, tone] = knobs else { return };
        self.shifter.formant = 100.0 / throat.max(1.0);
        for sample in samples {
            let loud = self.before.next(*sample);
            // An octave at most, so music and children don't fall apart.
            self.shifter.pitch = semitones(pitch - self.above.clamp(-1.0, 1.0) * 12.0 * closeness / 100.0);
            let voice = self.shifter.next(*sample);

            for (sum, filter) in self.sums.iter_mut().zip(&mut self.hears) {
                let band = filter.band(voice);
                *sum += band * band;
            }
            self.wait += 1;
            if self.wait >= self.every {
                self.wait = 0;
                self.look(loud, tone / 100.0);
            }

            let out = self.speaks.iter_mut().zip(self.gains).fold(voice, |s, (filter, gain)| s + filter.band(s) * gain);
            // As loud as the voice was.
            *sample = (out * (loud / self.after.next(out).max(1e-6)).min(1.4)).clamp(-1.0, 1.0);
        }
    }
}

plugin_sdk::export_effect!(Bruno);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    const RATE: f32 = 48_000.0;

    /// The end of a long sound, when the voice is known.
    fn settled(hz: f32, knobs: &[f32]) -> Vec<f32> {
        play::<Bruno>(&vowel(hz, RATE, 6.0), RATE, knobs).split_off(48_000 * 5)
    }

    #[test]
    fn it_behaves() {
        check::<Bruno>(&[(0.0, 100.0, 100.0), (-6.0, 6.0, 0.0), (80.0, 130.0, 110.0), (0.0, 100.0, 80.0)]);
    }

    #[test]
    fn low_and_high_voices_end_up_as_high_as_bruno() {
        for hz in [95.0, 143.0, 230.0] {
            let heard = pitch(&settled(hz, &[100.0, 0.0, 100.0, 0.0]), RATE);
            assert!((heard / HIGH - 1.0).abs() < 0.05, "{hz} became {heard}");
        }
    }

    #[test]
    fn without_closeness_only_the_pitch_knob_moves_it() {
        for (knob, hz) in [(0.0, 200.0), (-6.0, 141.4)] {
            let heard = pitch(&settled(200.0, &[0.0, knob, 100.0, 0.0]), RATE);
            assert!((heard / hz - 1.0).abs() < 0.02, "{knob} became {heard}");
        }
    }

    #[test]
    fn a_bigger_throat_rings_lower() {
        let low = |throat| around(&settled(120.0, &[0.0, 0.0, throat, 0.0]), 540.0, RATE);
        assert!(low(130.0) > low(100.0) * 1.3, "{} {}", low(130.0), low(100.0));
    }

    #[test]
    fn tone_brings_the_balance_closer() {
        // This voice has far less at 300 Hz than at 600, and Bruno almost as much.
        let balance = |tone| {
            let out = settled(143.0, &[0.0, 0.0, 100.0, tone]);
            around(&out, 300.0, RATE) / around(&out, 600.0, RATE)
        };
        assert!(balance(100.0) > balance(0.0) * 1.3, "{} {}", balance(100.0), balance(0.0));
    }
}
