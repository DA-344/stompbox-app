//! Ring modulation: the voice is multiplied by a steady tone, which hides its natural pitch.

use std::f32::consts::TAU;

use plugin_sdk::Effect;

pub struct Robot {
    sample_rate: f32,
    /// Position in the tone, from 0 to 1. Kept between blocks so the tone doesn't click.
    phase: f32,
}

impl Effect for Robot {
    fn new(sample_rate: f32) -> Self {
        Self { sample_rate, phase: 0.0 }
    }

    fn process(&mut self, samples: &mut [f32], knobs: &[f32]) {
        let &[tone, mix] = knobs else { return };
        let mix = mix / 100.0;
        for sample in samples {
            let robot = *sample * (self.phase * TAU).sin();
            *sample += (robot - *sample) * mix;
            self.phase = (self.phase + tone / self.sample_rate).fract();
        }
    }
}

plugin_sdk::export_effect!(Robot);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_mix_leaves_the_voice_alone() {
        let mut samples = [0.5; 64];
        Robot::new(48_000.0).process(&mut samples, &[90.0, 0.0]);
        assert_eq!(samples, [0.5; 64]);
    }

    #[test]
    fn full_mix_follows_the_tone() {
        // 100 Hz at 48 kHz: a full turn every 480 samples, so the peak is at 120 and the dip at 360.
        let mut samples = [1.0; 480];
        Robot::new(48_000.0).process(&mut samples, &[100.0, 100.0]);
        assert!(samples[0].abs() < 1e-3 && (samples[120] - 1.0).abs() < 1e-3 && (samples[360] + 1.0).abs() < 1e-3);
    }

    #[test]
    fn small_blocks_sound_the_same_as_one_big_one() {
        let (mut whole, mut parts) = ([0.7; 512], [0.7; 512]);
        Robot::new(48_000.0).process(&mut whole, &[90.0, 80.0]);
        let mut robot = Robot::new(48_000.0);
        parts.chunks_mut(100).for_each(|block| robot.process(block, &[90.0, 80.0]));
        assert_eq!(whole, parts);
    }
}
