//! Keeps fans, keyboards and breathing away from the others.

use std::collections::VecDeque;

use nnnoiseless::DenoiseState;

use crate::desk::loudest;

/// Lets nothing through while it's quieter than the user wants.
#[derive(Default)]
pub(crate) struct Gate {
    open: f32,
    /// How many more parts it stays open, so the ends of words aren't cut.
    left: u32,
}

/// Parts are 5 ms long.
const STAYS: u32 = 40;
const CLOSES: f32 = 1.0 / 20.0;

impl Gate {
    pub fn process(&mut self, samples: &mut [f32], limit: f32) {
        // Once open it takes a bit less, or it would flutter at the limit.
        let enough = if self.left > 0 { limit * 0.7 } else { limit };
        self.left = if loudest(samples) >= enough { STAYS } else { self.left.saturating_sub(1) };
        let to = if self.left > 0 { 1.0 } else { (self.open - CLOSES).max(0.0) };
        if self.open == 1.0 && to == 1.0 {
            return;
        }
        let step = (to - self.open) / samples.len().max(1) as f32;
        for sample in samples {
            self.open += step;
            *sample *= self.open;
        }
        self.open = to;
    }
}

const FRAME: usize = DenoiseState::FRAME_SIZE;
/// The only rate it knows.
const RATE: u32 = 48_000;
/// It wants the numbers of 16 bit sound.
const SCALE: f32 = 32_768.0;

/// Takes the noise out of the voice with a small neural network. Delays it by 20 ms, but only while it's used.
pub(crate) struct Cleaner {
    rate: u32,
    state: Box<DenoiseState<'static>>,
    running: bool,
    /// The network gets ready with the first frame, which takes memory. Better before anyone talks.
    warm: bool,
    to: Resampler,
    from: Resampler,
    frame: Vec<f32>,
    /// The frame before, which is the one that comes out.
    last: [f32; FRAME],
    ready: VecDeque<f32>,
}

impl Cleaner {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            state: DenoiseState::new(),
            running: false,
            warm: false,
            to: Resampler::new(rate, RATE),
            from: Resampler::new(RATE, rate),
            frame: Vec::with_capacity(FRAME),
            last: [0.0; FRAME],
            ready: VecDeque::with_capacity(rate as usize),
        }
    }

    pub fn process(&mut self, samples: &mut [f32], amount: f32) {
        if !self.warm {
            self.warm = true;
            self.state.process_frame(&mut [0.0; FRAME], &[0.0; FRAME]);
        }
        if amount <= 0.0 {
            self.running = false;
            return;
        }
        if !self.running {
            self.running = true;
            self.frame.clear();
            self.last.fill(0.0);
            self.ready.clear();
            // As much as can be missing while a frame fills up.
            self.ready.extend(std::iter::repeat_n(0.0, self.rate as usize / 100 + 8));
        }
        let Self { state, to, from, frame, last, ready, .. } = self;
        for &sample in &*samples {
            to.push(sample, |sample| {
                frame.push(sample * SCALE);
                if frame.len() < FRAME {
                    return;
                }
                let mut clean = [0.0; FRAME];
                state.process_frame(&mut clean, frame);
                for (clean, noisy) in clean.iter().zip(&*last) {
                    from.push((clean * amount + noisy * (1.0 - amount)) / SCALE, |sample| ready.push_back(sample));
                }
                last.copy_from_slice(frame);
                frame.clear();
            });
        }
        samples.iter_mut().for_each(|sample| *sample = ready.pop_front().unwrap_or(0.0));
    }
}

/// Changes how many samples a second there are.
struct Resampler {
    /// How far apart the new ones are, in old ones.
    step: f64,
    at: f64,
    near: [f32; 4],
}

impl Resampler {
    fn new(from: u32, to: u32) -> Self {
        Self { step: f64::from(from) / f64::from(to), at: 0.0, near: [0.0; 4] }
    }

    fn push(&mut self, sample: f32, mut out: impl FnMut(f32)) {
        if self.step == 1.0 {
            return out(sample);
        }
        self.near.rotate_left(1);
        self.near[3] = sample;
        while self.at < 1.0 {
            out(curve(self.near, self.at as f32));
            self.at += self.step;
        }
        self.at -= 1.0;
    }
}

/// Between the second and the third of four samples.
pub(crate) fn curve([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn power(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32
    }

    /// Like a fan: more of it down low.
    fn noise(count: usize) -> Vec<f32> {
        let mut seed = 1_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 65_536.0 - 0.5
        };
        let mut low = 0.0;
        let mut fan = || {
            low += (next() - low) * 0.1;
            low * 0.2
        };
        (0..count).map(|_| fan()).collect()
    }

    #[test]
    fn the_gate_lets_through_what_is_loud_enough() {
        let mut gate = Gate::default();
        let mut pass = |level: f32, parts: usize| {
            let mut part = [level; 240];
            (0..parts).for_each(|_| {
                part = [level; 240];
                gate.process(&mut part, 0.1);
            });
            part[239]
        };
        assert_eq!(pass(0.05, 100), 0.0);
        assert!((pass(0.5, 1) - 0.5).abs() < 1e-4, "opens at once");
        assert_eq!(pass(0.08, 100), 0.08, "a bit less is still fine");
        assert_eq!(pass(0.05, 20), 0.05, "not between words");
        assert_eq!(pass(0.05, 100), 0.0);
        let mut quiet = [0.001; 240];
        Gate::default().process(&mut quiet, 0.0);
        Gate { open: 1.0, left: 1 }.process(&mut quiet, 0.0);
        assert!(quiet[239] > 0.0, "off");
    }

    #[test]
    fn noise_goes_away_at_any_rate() {
        for rate in [16_000, 44_100, 48_000] {
            let mut cleaner = Cleaner::new(rate);
            let noisy = noise(rate as usize * 3);
            let mut clean = noisy.clone();
            clean.chunks_mut(rate as usize / 200).for_each(|part| cleaner.process(part, 1.0));
            let end = rate as usize;
            let left = power(&clean[end..]) / power(&noisy[end..]);
            assert!(left < 0.2, "{left} of it is left at {rate}");
            assert_eq!(cleaner.ready.capacity(), VecDeque::<f32>::with_capacity(rate as usize).capacity());
        }
    }

    #[test]
    fn no_sample_gets_lost_and_a_bit_is_in_step_with_the_rest() {
        for rate in [44_100, 48_000] {
            // Hardly cleaned, so it has to be the same, only later.
            let mut cleaner = Cleaner::new(rate);
            let wave: Vec<_> = (0..rate).map(|i| (i as f32 / rate as f32 * 300.0 * std::f32::consts::TAU).sin() * 0.5).collect();
            let mut out = wave.clone();
            out.chunks_mut(rate as usize / 200).for_each(|part| cleaner.process(part, 0.001));
            let half = rate as usize / 2;
            let best = (0..rate as usize / 25)
                .map(|late| out[half..].iter().zip(&wave[half - late..]).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / half as f32)
                .fold(f32::MAX, f32::min);
            assert!(best < 1e-4, "{best} at {rate}");
        }
    }

    #[test]
    fn it_does_nothing_while_it_is_off() {
        let mut cleaner = Cleaner::new(RATE);
        let mut samples = noise(480);
        let before = samples.clone();
        cleaner.process(&mut samples, 0.0);
        assert_eq!(samples, before);
    }
}
