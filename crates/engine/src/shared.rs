//! Sound that arrives while it plays, from other programs, over the voice.

use std::f32::consts::PI;

use rtrb::{Consumer, Producer, RingBuffer};

use crate::noise::curve;

/// How many programs at once.
const MOST: usize = 16;
/// Kept waiting, in seconds, because sound arrives in pieces of 10 ms, and a little late.
const RESERVE: f32 = 0.03;
/// Going quiet takes this many seconds, because cutting off clicks.
const FADE: f32 = 0.005;
/// How much faster or slower it may play to keep the reserve. Nobody hears that.
const BEND: f32 = 0.004;

/// Takes out what's too high for a slower microphone, or it would come back as other tones.
#[derive(Default)]
struct Dull([f32; 2]);

impl Dull {
    /// `cut` is a part of the sample rate. `q` says how sharp it is.
    fn next(&mut self, sample: f32, cut: f32, q: f32) -> f32 {
        let g = (PI * cut).tan();
        let [low, band] = self.0;
        let high = (sample - (1.0 / q + g) * band - low) / (1.0 + g * (g + 1.0 / q));
        let (new_band, passed) = (band + g * high, low + g * (band + g * high));
        self.0 = [passed + g * new_band, new_band + g * high];
        passed
    }
}

struct Tap {
    from: Consumer<f32>,
    /// The four closest samples, and how far it is between the middle ones.
    near: [f32; 4],
    at: f32,
    dull: [Dull; 2],
    /// How much is usually waiting. Moves slowly.
    usual: f32,
    fade: f32,
    playing: bool,
}

/// Outside the audio thread.
pub struct Sharer {
    new: Producer<Tap>,
    /// They come back here, so their memory is freed outside the audio thread.
    done: Consumer<Tap>,
}

impl Sharer {
    /// `from` is mono, with [`crate::SHARED_RATE`] samples a second. It's over when its other side is dropped.
    pub fn add(&mut self, from: Consumer<f32>) {
        while self.done.pop().is_ok() {}
        // Without room it's dropped, and whoever fills it notices.
        let _ = self.new.push(Tap { from, near: [0.0; 4], at: 0.0, dull: Default::default(), usual: 0.0, fade: 0.0, playing: false });
    }
}

pub(crate) struct Shared {
    new: Consumer<Tap>,
    done: Producer<Tap>,
    taps: Vec<Tap>,
    /// How many samples of theirs there are for one of ours.
    step: f32,
    reserve: f32,
    fade: f32,
}

/// `rate` is of what arrives.
pub(crate) fn shared(rate: u32, own_rate: u32) -> (Sharer, Shared) {
    let (new, received) = RingBuffer::new(MOST);
    // Room for all there can be, so giving one back never fails.
    let (finished, done) = RingBuffer::new(MOST * 3);
    let shared = Shared {
        new: received,
        done: finished,
        taps: Vec::with_capacity(MOST),
        step: rate as f32 / own_rate as f32,
        reserve: rate as f32 * RESERVE,
        fade: 1.0 / (own_rate as f32 * FADE),
    };
    (Sharer { new, done }, shared)
}

impl Shared {
    /// Fills `out` with everything that has arrived.
    pub fn fill(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        while self.taps.len() < MOST
            && let Ok(tap) = self.new.pop()
        {
            self.taps.push(tap);
        }
        let mut i = 0;
        while i < self.taps.len() {
            self.taps[i].add_to(out, self.step, self.reserve, self.fade);
            if self.taps[i].over() {
                let tap = self.taps.swap_remove(i);
                if let Err(rtrb::PushError::Full(tap)) = self.done.push(tap) {
                    // Can't happen with this much room. Leaking beats freeing memory here.
                    std::mem::forget(tap);
                }
            } else {
                i += 1;
            }
        }
    }
}

impl Tap {
    fn over(&self) -> bool {
        self.from.is_abandoned() && !self.playing
    }

    fn add_to(&mut self, out: &mut [f32], step: f32, reserve: f32, fade: f32) {
        let needed = out.len() as f32 * step * (1.0 + BEND) + 4.0;
        let mut waiting = self.from.slots() as f32;
        if !self.playing {
            // The rest of one that's over isn't worth starting for.
            if self.from.is_abandoned() || waiting < reserve + needed {
                return;
            }
            self.playing = true;
            self.usual = reserve + needed;
        }
        // Too far behind: skip ahead, or the delay would stay.
        if waiting > needed + reserve * 5.0
            && let Ok(old) = self.from.read_chunk((waiting - needed - reserve) as usize)
        {
            old.commit_all();
            waiting = needed + reserve;
            self.usual = waiting;
        }
        // The two clocks differ a little, which would add up.
        self.usual += (waiting - self.usual) * 0.02;
        let step = step * (1.0 + ((self.usual - needed - reserve) / reserve * BEND).clamp(-BEND, BEND));
        // Enough for this time, but maybe not for the next one.
        let ending = waiting < needed || self.from.is_abandoned();
        for sample in out {
            self.at += step;
            while self.at >= 1.0 {
                self.at -= 1.0;
                self.near.rotate_left(1);
                let mut new = self.from.pop().unwrap_or(0.0);
                if step > 1.2 {
                    // Together they're flat up to there.
                    for (dull, q) in self.dull.iter_mut().zip([0.541, 1.307]) {
                        new = dull.next(new, 0.42 / step, q);
                    }
                }
                self.near[3] = new;
            }
            self.fade = if ending { (self.fade - fade).max(0.0) } else { (self.fade + fade).min(1.0) };
            *sample += curve(self.near, self.at) * self.fade;
        }
        // Builds up the reserve again before going on.
        if ending && self.fade <= 0.0 {
            self.playing = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    fn tone(i: usize) -> f32 {
        ((i as f64 / 48_000.0 * 440.0).fract() as f32 * TAU).sin() * 0.5
    }

    /// Plays a tone for some seconds. Theirs runs `drift` times as fast as it should.
    fn play(own_rate: u32, drift: f64, seconds: usize, tone: impl Fn(usize) -> f32) -> Vec<f32> {
        let (mut sharer, mut shared) = shared(48_000, own_rate);
        let (mut program, from) = RingBuffer::new(48_000);
        sharer.add(from);
        let (mut sent, mut heard) = (0, Vec::new());
        let mut part = vec![0.0; own_rate as usize / 200];
        for i in 0..seconds * 200 {
            // In pieces of 10 ms, like Windows.
            let due = (i as f64 / 2.0 * drift).floor() as usize * 480;
            while sent < due {
                program.push(tone(sent)).unwrap();
                sent += 1;
            }
            shared.fill(&mut part);
            heard.extend(&part);
        }
        heard
    }

    /// How far each sample is from where a clean tone would go next.
    fn worst_jump(samples: &[f32], rate: u32) -> f32 {
        let turn = 2.0 * (440.0 / rate as f32 * TAU).cos();
        samples.windows(3).map(|w| (w[0] + w[2] - turn * w[1]).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn it_arrives_clean_at_any_rate_and_with_other_clocks() {
        for rate in [16_000, 44_100, 48_000, 96_000] {
            for drift in [0.9995, 1.0, 1.0005] {
                let heard = play(rate, drift, 20, tone);
                let settled = &heard[rate as usize..];
                let jump = worst_jump(settled, rate);
                assert!(jump < 0.004, "{rate} {drift}: {jump}");
                let up = settled.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count();
                assert!((8340..=8380).contains(&up), "{rate} {drift}: {up}");
            }
        }
    }

    #[test]
    fn what_is_too_high_for_a_slow_microphone_is_taken_out() {
        // 13 kHz, which would sound like 3 kHz.
        let heard = play(16_000, 1.0, 2, |i| ((i as f64 / 48_000.0 * 13_000.0).fract() as f32 * TAU).sin());
        let most = heard[16_000..].iter().fold(0.0_f32, |most, s| most.max(s.abs()));
        assert!(most < 0.15, "{most}");
    }

    #[test]
    fn it_starts_and_ends_without_clicks_and_goes_on_after_a_gap() {
        let (mut sharer, mut shared) = shared(48_000, 48_000);
        let (mut program, from) = RingBuffer::new(48_000);
        sharer.add(from);
        let mut heard = Vec::new();
        let mut go = |shared: &mut Shared, times: usize| {
            for _ in 0..times {
                let mut part = [0.0; 240];
                shared.fill(&mut part);
                heard.extend(part);
            }
            heard[heard.len() - 1]
        };
        (0..4800).for_each(|_| program.push(0.5).unwrap());
        assert!((go(&mut shared, 10) - 0.5).abs() < 1e-3);
        assert_eq!(go(&mut shared, 30), 0.0, "ran out");
        (0..4800).for_each(|_| program.push(0.5).unwrap());
        assert!((go(&mut shared, 10) - 0.5).abs() < 1e-3, "back again");
        assert_eq!(shared.taps.len(), 1);
        drop(program);
        assert_eq!(go(&mut shared, 3), 0.0);
        assert!(shared.taps.is_empty());
        assert!(heard.windows(2).all(|w| (w[0] - w[1]).abs() < 0.02), "no clicks");
    }

    #[test]
    fn it_never_stays_far_behind() {
        let (mut sharer, mut shared) = shared(48_000, 48_000);
        let (mut program, from) = RingBuffer::new(48_000);
        sharer.add(from);
        (0..40_000).for_each(|i| program.push(i as f32).unwrap());
        let mut part = [0.0; 240];
        shared.fill(&mut part);
        assert!(program.slots() > 45_000, "{} waiting", 48_000 - program.slots());
    }
}
