//! A lower voice from a bigger body, that bounces like a laugh, with sleigh bells behind it.

use std::f32::consts::TAU;

use plugin_sdk::{Effect, voice::{Filter, Follower, Shifter, semitones}};

/// How many times a second a laugh goes "ho".
const HOS: f32 = 5.0;
/// How many times a second the sleigh goes back and forth. The bells ring twice each time.
const SHAKES: f32 = 3.5;
/// The tones of the bells, in Hz. They don't fit together, which makes them sound like metal.
const BELLS: [f32; 5] = [3130.0, 4270.0, 5390.0, 6710.0, 8230.0];

pub struct Santa {
    sample_rate: f32,
    shifter: Shifter,
    chest: Filter,
    /// Positions in the laugh, the shaking and each bell, from 0 to 1. Kept between blocks so nothing clicks.
    laugh: f32,
    shake: f32,
    bells: [f32; BELLS.len()],
    before: Follower,
    after: Follower,
}

impl Santa {
    /// The next sample of the sleigh bells, from -1 to 1.
    fn jingle(&mut self) -> f32 {
        self.shake = (self.shake + SHAKES / self.sample_rate).fract();
        // The way back is softer than the way there.
        let (ring, strength) = if self.shake < 0.5 { (self.shake * 2.0, 1.0) } else { (self.shake * 2.0 - 1.0, 0.6) };
        let seconds = ring / (SHAKES * 2.0);
        let fade = (seconds * 1000.0).min(1.0) * (-seconds * 22.0).exp() * (1.0 - ring);
        let mut sum = 0.0;
        for (phase, tone) in self.bells.iter_mut().zip(BELLS) {
            // A low sample rate can't hold the highest bells.
            if tone < self.sample_rate * 0.45 {
                *phase = (*phase + tone / self.sample_rate).fract();
                sum += (*phase * TAU).sin();
            }
        }
        sum / BELLS.len() as f32 * fade * strength
    }
}

impl Effect for Santa {
    fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            shifter: Shifter::new(sample_rate),
            chest: Filter::default(),
            laugh: 0.0,
            shake: 0.0,
            bells: [0.0; BELLS.len()],
            before: Follower::new(0.1, 0.5, sample_rate),
            after: Follower::new(0.1, 0.5, sample_rate),
        }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[depth, belly, jolly, bells] = knobs else { return };
        let (belly, jolly, bells) = (belly.max(1.0) / 100.0, jolly / 100.0, bells / 100.0);
        self.shifter.formant = 1.0 / belly;
        self.chest.set(180.0, 0.7, self.sample_rate);
        // A bigger belly also resonates more.
        let warmth = (belly - 1.0).max(0.0) * 1.2;
        for sample in samples {
            let loud = self.before.next(*sample);

            // Every "ho" starts loud and high, and sinks.
            self.laugh = (self.laugh + HOS / self.sample_rate).fract();
            let sink = 0.5 - 0.5 * (self.laugh * TAU).cos();
            self.shifter.pitch = semitones(jolly * (0.8 - 1.6 * sink) - depth);
            let voice = self.shifter.next(*sample) * (1.0 - jolly * 0.6 * sink);
            let voice = (voice + self.chest.low(voice) * warmth) / (1.0 + warmth * 0.5);

            // The bells are as loud as the voice, so they're quiet when nobody speaks.
            let out = voice + self.jingle() * loud * bells * 1.2;
            // All together it never gets much louder than the voice was.
            *sample = out * (loud * 1.1 / self.after.next(out).max(1e-6)).min(1.0);
        }
    }
}

plugin_sdk::export_effect!(Santa);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn it_behaves() {
        check::<Santa>(&[(0.0, 12.0, 4.0), (100.0, 150.0, 120.0), (0.0, 100.0, 30.0), (0.0, 100.0, 20.0)]);
    }

    #[test]
    fn the_voice_goes_down() {
        let out = play::<Santa>(&vowel(160.0, RATE, 1.0), RATE, &[5.0, 100.0, 0.0, 0.0]);
        // Five semitones below 160 Hz.
        assert!((pitch(&out[9600..], RATE) / 119.9 - 1.0).abs() < 0.02);
    }

    #[test]
    fn a_belly_makes_the_body_bigger() {
        let voice = vowel(120.0, RATE, 1.0);
        let low = |belly| around(&play::<Santa>(&voice, RATE, &[0.0, belly, 0.0, 0.0])[9600..], 467.0, RATE);
        assert!(low(150.0) > low(100.0) * 1.3, "{} {}", low(150.0), low(100.0));
    }

    #[test]
    fn jolly_bounces() {
        let voice = vowel(120.0, RATE, 1.0);
        // The loudest moment compared to the quietest.
        let bounce = |jolly| {
            let out = play::<Santa>(&voice, RATE, &[4.0, 120.0, jolly, 0.0]);
            let parts: Vec<f32> = out[19_200..38_400].chunks(1920).map(loudness).collect();
            parts.iter().copied().fold(0.0, f32::max) / parts.iter().copied().fold(f32::MAX, f32::min)
        };
        assert!(bounce(100.0) > bounce(0.0) * 1.5, "{} {}", bounce(100.0), bounce(0.0));
    }

    #[test]
    fn the_bells_stop_when_the_voice_does() {
        let mut sound = vowel(120.0, RATE, 1.0);
        let voice = sound.len();
        sound.extend([0.0; 192_000]);
        let with = play::<Santa>(&sound, RATE, &[4.0, 120.0, 0.0, 100.0]);
        let without = play::<Santa>(&sound, RATE, &[4.0, 120.0, 0.0, 0.0]);
        let ringing = |out: &[f32]| around(&out[9600..voice], BELLS[1], RATE);
        assert!(ringing(&with) > ringing(&without) * 1.5, "{} {}", ringing(&with), ringing(&without));
        assert!(loudness(&with[with.len() - 9600..]) < 1e-3);
    }
}
