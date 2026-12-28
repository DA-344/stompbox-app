//! Brings any voice close to Bruno's: just as deep, as lively, from a throat as big, and with the same balance of low and
//! high tones. It listens to who speaks and works out the difference, so it fits low and high voices.

use plugin_sdk::{Effect, voice::{Filter, Follower, Shifter, Smooth, semitones}};

/// How high Bruno usually speaks, in Hz, and how much that goes up and down, in octaves. Without the lowest and highest fifth.
const HIGH: f32 = 106.0;
const LIVELY: f32 = 0.316;
/// How strong that voice is around some frequencies: Hz, and dB compared to all of them together.
const TONE: [(f32, f32); 8] = [
    (120.0, -9.3), (220.0, -6.6), (400.0, -4.6), (720.0, -6.7), (1300.0, -11.9), (2300.0, -15.9), (4000.0, -20.9), (6500.0, -26.1),
];
/// How wide those are, and how many dB one changes at most.
const WIDTH: f32 = 1.7;
const MOST: f32 = 10.0;
/// How often it looks at the voice, in seconds, and how many seconds of its tone it remembers.
const LOOK: f32 = 0.01;
const MEMORY: f32 = 10.0;
/// It keeps one pitch every few looks. All of them are ten seconds of voice too, and with a second of it it knows enough.
const EACH: usize = 8;
const PITCHES: usize = 128;
const ENOUGH: usize = 12;

pub struct Bruno {
    shifter: Shifter,
    /// Samples until the next look, and how many there are between two.
    wait: usize,
    every: usize,

    /// Looks with a voice so far, and its last pitches, in octaves above Bruno.
    looks: usize,
    pitches: [f32; PITCHES],
    /// Where the voice usually is, how far from there it is now, and how many times as lively it should be.
    above: f32,
    away: f32,
    lively: f32,
    /// The same three, without jumps.
    smooth: [Smooth; 3],

    /// Seconds of voice that `power` knows about.
    heard: f32,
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
            let high = (hz / HIGH).log2();
            if self.looks.is_multiple_of(EACH) {
                self.learn(high, self.looks / EACH);
            }
            self.looks += 1;
            self.away = (high - self.above).clamp(-0.5, 0.5);

            self.heard = (self.heard + LOOK).min(MEMORY);
            let pace = LOOK / self.heard;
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
            *gain += (10.0_f32.powf(off * sure * tone / 20.0) - 1.0 - *gain) * 0.05;
        }
    }

    /// Works out where the voice usually is. The middle of all pitches, so a shout or a wrong one doesn't move it.
    fn learn(&mut self, high: f32, count: usize) {
        self.pitches[count % PITCHES] = high;
        let known = (count + 1).min(PITCHES);
        let mut sorted = self.pitches;
        sorted[..known].sort_unstable_by(f32::total_cmp);
        let at = |part: f32| sorted[((known - 1) as f32 * part) as usize];
        self.above = at(0.5) * (known as f32 / ENOUGH as f32).min(1.0);
        if known >= ENOUGH {
            self.lively = (LIVELY / (at(0.8) - at(0.2)).max(0.01)).clamp(0.6, 1.1);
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
            looks: 0,
            pitches: [0.0; PITCHES],
            above: 0.0,
            away: 0.0,
            lively: 1.0,
            smooth: [0.3, 0.015, 0.3].map(|seconds| Smooth::new(seconds, sample_rate)),
            heard: 0.3,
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
            let [above, away, lively] = &mut self.smooth;
            // Not further than this, so music and children don't fall apart.
            let above = above.next(self.above).clamp(-1.3, 1.3);
            let octaves = away.next(self.away) * (lively.next(self.lively) - 1.0) - above;
            self.shifter.pitch = semitones(pitch + octaves * 12.0 * closeness / 100.0);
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
        check::<Bruno>(&[(0.0, 100.0, 100.0), (-6.0, 6.0, 0.0), (80.0, 130.0, 103.0), (0.0, 100.0, 100.0)]);
    }

    #[test]
    fn low_and_high_voices_end_up_as_deep_as_bruno() {
        for hz in [90.0, 106.0, 145.0, 230.0] {
            let heard = pitch(&settled(hz, &[100.0, 0.0, 100.0, 0.0]), RATE);
            assert!((heard / HIGH - 1.0).abs() < 0.04, "{hz} became {heard}");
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
    fn a_voice_that_goes_up_and_down_a_lot_does_it_less() {
        // Half a second low, half a second high, and so on.
        let both = [vowel(130.0, RATE, 0.5), vowel(180.0, RATE, 0.5)].concat();
        let voice = both.repeat(8);
        let apart = |closeness| {
            let out = play::<Bruno>(&voice, RATE, &[closeness, 0.0, 100.0, 0.0]);
            let (low, high) = out[voice.len() - both.len()..].split_at(both.len() / 2);
            pitch(&high[9600..], RATE) / pitch(&low[9600..], RATE)
        };
        assert!((apart(0.0) / 1.385 - 1.0).abs() < 0.03, "{}", apart(0.0));
        assert!((1.15..1.31).contains(&apart(100.0)), "{}", apart(100.0));
    }

    #[test]
    fn a_shout_does_not_move_the_rest() {
        let mut voice = vowel(140.0, RATE, 6.0);
        voice.extend(vowel(280.0, RATE, 1.0));
        let shouted = voice.len();
        voice.extend(vowel(140.0, RATE, 1.0));
        let out = play::<Bruno>(&voice, RATE, &[100.0, 0.0, 100.0, 0.0]);
        let heard = pitch(&out[shouted + 9600..], RATE);
        assert!((heard / HIGH - 1.0).abs() < 0.04, "{heard}");
    }

    #[test]
    fn a_bigger_throat_rings_lower() {
        let low = |throat| around(&settled(120.0, &[0.0, 0.0, throat, 0.0]), 540.0, RATE);
        assert!(low(130.0) > low(100.0) * 1.3, "{} {}", low(130.0), low(100.0));
    }

    #[test]
    fn tone_brings_the_balance_closer() {
        // This voice has far less at 300 Hz than at 600, and Bruno about as much.
        let balance = |tone| {
            let out = settled(143.0, &[0.0, 0.0, 100.0, tone]);
            around(&out, 300.0, RATE) / around(&out, 600.0, RATE)
        };
        assert!(balance(100.0) > balance(0.0) * 1.3, "{} {}", balance(100.0), balance(0.0));
    }
}
