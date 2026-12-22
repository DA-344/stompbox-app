//! A big dark room.

use plugin_sdk::{Effect, voice::{Follower, Room}};

pub struct Cave {
    room: Room,
    voice: Follower,
    echo: Follower,
}

impl Effect for Cave {
    fn new(sample_rate: f32) -> Self {
        Self { room: Room::new(sample_rate), voice: Follower::new(0.2, 1.0, sample_rate), echo: Follower::new(0.2, 1.0, sample_rate) }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[size, decay, mix] = knobs else { return };
        let mix = mix / 100.0;
        for sample in samples {
            let echo = self.room.next(*sample, size / 100.0, decay, 0.35);
            // A long echo piles up. It never gets much louder than the voice was.
            let limit = (self.voice.next(*sample) * 1.2 / self.echo.next(echo).max(1e-6)).min(1.0);
            *sample = *sample * (1.0 - mix * mix) + echo * limit * mix * 1.3;
        }
    }
}

plugin_sdk::export_effect!(Cave);

#[cfg(test)]
mod tests {
    use plugin_sdk::testing::*;

    use super::*;

    #[test]
    fn it_behaves() {
        check::<Cave>(&[(0.0, 100.0, 70.0), (1.0, 10.0, 4.0), (0.0, 100.0, 45.0)]);
    }

    #[test]
    fn it_goes_on_after_the_voice() {
        let mut sound = vowel(130.0, 48_000.0, 0.5);
        sound.extend([0.0; 48_000]);
        let after = |mix| loudness(&play::<Cave>(&sound, 48_000.0, &[70.0, 4.0, mix])[36_000..48_000]);
        assert!(after(45.0) > 0.002);
        assert_eq!(after(0.0), 0.0);
    }

    #[test]
    fn no_mix_leaves_the_voice_alone() {
        let voice = vowel(120.0, 48_000.0, 0.2);
        assert_eq!(play::<Cave>(&voice, 48_000.0, &[70.0, 4.0, 0.0]), voice);
    }
}
