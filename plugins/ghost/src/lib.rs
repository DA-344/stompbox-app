//! Breath in the shape of the voice, in a cold hall.

use plugin_sdk::{Effect, voice::{Filter, Noise, Room, Vocoder}};

pub struct Ghost {
    sample_rate: f32,
    vocoder: Vocoder,
    noise: Noise,
    air: Filter,
    room: Room,
}

impl Effect for Ghost {
    fn new(sample_rate: f32) -> Self {
        Self { sample_rate, vocoder: Vocoder::new(sample_rate), noise: Noise::new(), air: Filter::default(), room: Room::new(sample_rate) }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[whisper, chill] = knobs else { return };
        let (whisper, chill) = (whisper / 100.0, chill / 100.0);
        self.air.set(500.0, 0.7, self.sample_rate);
        for sample in samples {
            let breath = self.vocoder.next(*sample, self.noise.sample()) * 22.0;
            // A whisper has hardly any lows.
            let (low, middle, high) = self.air.split(breath);
            let breath = (low * 0.4 + middle + high * 1.6).tanh();
            let voice = *sample + (breath - *sample) * whisper;
            *sample = voice + self.room.next(voice, 0.8, 3.0, 0.8) * chill * 0.9;
        }
    }
}

plugin_sdk::export_effect!(Ghost);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Ghost>(&[(0.0, 100.0, 80.0), (0.0, 100.0, 30.0)]);
    }

    #[test]
    fn a_whisper_has_no_pitch() {
        let voice = vowel(130.0, 48_000.0, 1.0);
        // How much one vibration looks like the next.
        let alike = |whisper| {
            let out = play::<Ghost>(&voice, 48_000.0, &[whisper, 0.0]);
            let (a, b) = (&out[20_000..40_000], &out[20_369..40_369]);
            a.iter().zip(b).map(|(a, b)| a * b).sum::<f32>() / a.iter().map(|a| a * a).sum::<f32>()
        };
        assert!(alike(0.0) > 0.95 && alike(100.0) < 0.3, "{} {}", alike(0.0), alike(100.0));
    }
}
