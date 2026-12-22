//! Parts to build voices from. Everything takes one sample at a time, and allocates only in `new`.

use std::f32::consts::{PI, TAU};

/// How many times as high a pitch is, for a number of semitones.
pub fn semitones(n: f32) -> f32 {
    (n / 12.0).exp2()
}

/// From -1 to 1, always the same after `new`.
pub struct Noise(u32);

impl Noise {
    pub fn new() -> Self {
        Self(0x9e37_79b9)
    }

    pub fn sample(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / (u32::MAX / 2) as f32 - 1.0
    }
}

impl Default for Noise {
    fn default() -> Self {
        Self::new()
    }
}

/// Lets through what's below, above or around a frequency.
#[derive(Clone, Default)]
pub struct Filter {
    set: (f32, f32),
    g: f32,
    k: f32,
    a: f32,
    state: [f32; 2],
}

impl Filter {
    /// Higher `q` rings more. 0.7 is flat. Can be called at any time, and only costs something when it changes.
    pub fn set(&mut self, hz: f32, q: f32, sample_rate: f32) {
        if self.set != (hz, q) {
            self.set = (hz, q);
            self.g = (PI * (hz / sample_rate).clamp(0.0001, 0.45)).tan();
            self.k = 1.0 / q;
            self.a = 1.0 / (1.0 + self.g * (self.g + self.k));
        }
    }

    /// What's below, around and above.
    pub fn split(&mut self, sample: f32) -> (f32, f32, f32) {
        let [one, two] = self.state;
        let high = (sample - (self.k + self.g) * one - two) * self.a;
        let band = one + self.g * high;
        let low = two + self.g * band;
        // Numbers close to 0 are slow to calculate with.
        let tidy = |x: f32| if x.abs() < 1e-15 { 0.0 } else { x };
        self.state = [tidy(band + self.g * high), tidy(low + self.g * band)];
        (low, band * self.k, high)
    }

    pub fn low(&mut self, sample: f32) -> f32 {
        self.split(sample).0
    }

    /// As loud as before at the frequency itself.
    pub fn band(&mut self, sample: f32) -> f32 {
        self.split(sample).1
    }

    pub fn high(&mut self, sample: f32) -> f32 {
        self.split(sample).2
    }
}

/// Follows how loud something is.
pub struct Follower {
    up: f32,
    down: f32,
    pub level: f32,
}

impl Follower {
    /// How many seconds it takes to go up and down.
    pub fn new(up: f32, down: f32, sample_rate: f32) -> Self {
        let pace = |seconds: f32| 1.0 - (-1.0 / (seconds * sample_rate)).exp();
        Self { up: pace(up), down: pace(down), level: 0.0 }
    }

    pub fn next(&mut self, sample: f32) -> f32 {
        let loud = sample.abs();
        self.level += (loud - self.level) * if loud > self.level { self.up } else { self.down };
        if self.level < 1e-12 {
            self.level = 0.0;
        }
        self.level
    }
}

/// Goes to a new value little by little, because jumping there clicks.
pub struct Smooth {
    pace: f32,
    value: Option<f32>,
}

impl Smooth {
    pub fn new(seconds: f32, sample_rate: f32) -> Self {
        Self { pace: 1.0 - (-1.0 / (seconds * sample_rate)).exp(), value: None }
    }

    pub fn next(&mut self, to: f32) -> f32 {
        let value = self.value.map_or(to, |now| now + (to - now) * self.pace);
        self.value = Some(value);
        value
    }
}

/// Remembers the last seconds.
pub struct Delay {
    samples: Vec<f32>,
    at: usize,
}

impl Delay {
    pub fn new(seconds: f32, sample_rate: f32) -> Self {
        Self { samples: vec![0.0; ((seconds * sample_rate) as usize + 8).next_power_of_two()], at: 0 }
    }

    pub fn push(&mut self, sample: f32) {
        self.at = (self.at + 1) & (self.samples.len() - 1);
        self.samples[self.at] = sample;
    }

    /// The sample from `ago` samples before the last one. Can be between two.
    pub fn read(&self, ago: f32) -> f32 {
        let ago = ago.clamp(1.0, (self.samples.len() - 4) as f32);
        let whole = ago as usize;
        let near = |offset: usize| self.samples[(self.at + self.samples.len() + 1 - whole - offset) & (self.samples.len() - 1)];
        between([near(0), near(1), near(2), near(3)], ago - whole as f32)
    }
}

/// A smooth curve through four samples, somewhere between the two in the middle.
fn between([a, b, c, d]: [f32; 4], t: f32) -> f32 {
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

const LINES: usize = 8;
/// In seconds. They have nothing in common, so their echoes don't pile up.
const LENGTHS: [f32; LINES] = [0.0297, 0.0371, 0.0411, 0.0437, 0.0533, 0.0617, 0.0683, 0.0797];

/// The sound of a big room, without the voice itself.
pub struct Room {
    sample_rate: f32,
    lines: [Delay; LINES],
    dull: [f32; LINES],
    size: Smooth,
}

impl Room {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate,
            lines: LENGTHS.map(|seconds| Delay::new(seconds * 2.0, sample_rate)),
            dull: [0.0; LINES],
            size: Smooth::new(0.3, sample_rate),
        }
    }

    /// `size` goes from 0 to 1, `decay` is how many seconds it can be heard, and `bright` goes from 0 to 1.
    pub fn next(&mut self, sample: f32, size: f32, decay: f32, bright: f32) -> f32 {
        let size = self.size.next(0.2 + size * 1.7);
        let mut heard = [0.0; LINES];
        for (i, line) in self.lines.iter().enumerate() {
            let raw = line.read(LENGTHS[i] * size * self.sample_rate);
            self.dull[i] += (raw - self.dull[i]) * (0.15 + 0.8 * bright);
            // 60 dB less after `decay`, whatever the length is. Close enough to an exact power, and much faster.
            heard[i] = self.dull[i] * (-6.9 * LENGTHS[i] * size / decay).exp();
            if heard[i].abs() < 1e-15 {
                heard[i] = 0.0;
            }
        }
        // Each one goes into all of the others, and nothing gets louder.
        let shared = heard.iter().sum::<f32>() * 2.0 / LINES as f32;
        for (line, heard) in self.lines.iter_mut().zip(heard) {
            line.push(sample * 0.35 + heard - shared);
        }
        heard.iter().enumerate().map(|(i, h)| if i % 2 == 0 { *h } else { -h }).sum::<f32>() * 0.7
    }
}

const BANDS: usize = 20;

/// Gives another sound the shape of the voice, so it speaks.
pub struct Vocoder {
    bands: Vec<([Filter; 2], [Filter; 2], Follower)>,
}

impl Vocoder {
    pub fn new(sample_rate: f32) -> Self {
        let (low, high) = (110.0_f32, 7500.0_f32.min(sample_rate * 0.42));
        let step = (high / low).powf(1.0 / (BANDS - 1) as f32);
        let band = |i: usize| {
            let mut filter = Filter::default();
            filter.set(low * step.powi(i as i32), 1.0 / (step.sqrt() - 1.0 / step.sqrt()) * 0.8, sample_rate);
            let follower = Follower::new(0.003, 0.012, sample_rate);
            ([filter.clone(), filter.clone()], [filter.clone(), filter], follower)
        };
        Self { bands: (0..BANDS).map(band).collect() }
    }

    /// `sound` works best with something at every frequency, like a saw or noise, about as loud as 1.
    pub fn next(&mut self, voice: f32, sound: f32) -> f32 {
        let mut out = 0.0;
        for (hears, speaks, follower) in &mut self.bands {
            let level = follower.next(hears.iter_mut().fold(voice, |s, f| f.band(s)));
            out += speaks.iter_mut().fold(sound, |s, f| f.band(s)) * level;
        }
        out
    }
}

/// How often the pitch is looked at, and how low and high voices go.
const LOOKS_PER_SECOND: f32 = 200.0;
const LOWEST: f32 = 65.0;
const HIGHEST: f32 = 600.0;
/// Pitches are looked for in a copy with about this many samples a second.
const SLOW_RATE: f32 = 8000.0;
/// How many of those are compared.
const COMPARED: usize = 200;
/// How long the pieces of a sound without a pitch are, like an "s".
const PIECE: f32 = 0.006;

/// Changes the pitch of a voice, and separately how big whoever speaks is. Cuts the voice into pieces of one vibration,
/// and puts them back closer together or further apart. Adds two or three vibrations of delay, from 10 to 30 ms.
pub struct Shifter {
    sample_rate: f32,
    /// How many times as high.
    pub pitch: f32,
    /// How many times as small a throat it comes from. 1 keeps the user's own, whatever the pitch.
    pub formant: f32,
    input: Vec<f32>,
    output: Vec<f32>,
    now: usize,

    soften: [Filter; 2],
    slow: Vec<f32>,
    slow_step: usize,
    slow_count: usize,
    found: [f32; 3],

    voiced: bool,
    /// How many samples one vibration has.
    period: f32,
    /// The middle of the piece that's being used, and of the next one in the output.
    mark: f32,
    next: f32,
    noise: Noise,
}

impl Shifter {
    pub fn new(sample_rate: f32) -> Self {
        // A power of 2, so places in it can go around.
        let size = ((sample_rate * 0.15) as usize).next_power_of_two();
        let mut soften = Filter::default();
        soften.set(450.0, 0.7, sample_rate);
        Self {
            sample_rate,
            pitch: 1.0,
            formant: 1.0,
            input: vec![0.0; size],
            output: vec![0.0; size],
            now: size,
            soften: [soften.clone(), soften],
            slow: vec![0.0; COMPARED + (SLOW_RATE * 1.5 / LOWEST) as usize + 2],
            slow_step: (sample_rate / SLOW_RATE).round().max(1.0) as usize,
            slow_count: 0,
            found: [0.0; 3],
            voiced: false,
            period: sample_rate * PIECE,
            mark: size as f32 - sample_rate * PIECE * 2.0,
            next: size as f32,
            noise: Noise::new(),
        }
    }

    /// The pitch of the voice right now, in Hz. None for breath, an "s", or silence.
    pub fn heard(&self) -> Option<f32> {
        self.voiced.then_some(self.sample_rate / self.period)
    }

    pub fn next(&mut self, sample: f32) -> f32 {
        let mask = self.input.len() - 1;
        self.input[self.now & mask] = sample;
        let soft = self.soften.iter_mut().fold(sample, |s, f| f.low(s));
        if self.now.is_multiple_of(self.slow_step) {
            let place = self.slow_count % self.slow.len();
            self.slow[place] = soft;
            self.slow_count += 1;
            let every = (self.sample_rate / self.slow_step as f32 / LOOKS_PER_SECOND) as usize;
            if self.slow_count.is_multiple_of(every.max(1)) {
                self.listen();
            }
        }
        while self.next - self.half() <= self.now as f32 {
            self.lay();
        }
        let out = std::mem::take(&mut self.output[self.now & mask]);
        self.now += 1;
        // Places are kept as f32, which stops being exact with big numbers.
        if self.now >= self.input.len() * 3 {
            let back = self.input.len() * 2;
            self.now -= back;
            self.mark -= back as f32;
            self.next -= back as f32;
        }
        out
    }

    fn half(&self) -> f32 {
        // What's written ahead has to fit.
        (self.period / self.formant.clamp(0.4, 2.5)).min(self.output.len() as f32 * 0.45)
    }

    /// Finds the pitch: how far apart the voice looks the same.
    fn listen(&mut self) {
        let rate = self.sample_rate / self.slow_step as f32;
        let (shortest, longest) = ((rate / HIGHEST) as usize, ((rate / LOWEST) as usize).min(self.slow.len() - COMPARED - 1));
        let length = self.slow.len();
        let ago = |i: usize| self.slow[(self.slow_count + length * 2 - 1 - i) % length];
        let alike = |lag: usize| {
            let (mut same, mut all) = (0.0, 1e-9);
            for i in 0..COMPARED {
                let (a, b) = (ago(i), ago(i + lag));
                same += a * b;
                all += a * a + b * b;
            }
            (2.0 * same / all, all)
        };
        let loud = alike(1).1 / (COMPARED * 2) as f32 > 1e-7;
        let mut best: Option<(f32, f32)> = None;
        if loud {
            let mut scores = [0.0; 400];
            let longest = longest.min(scores.len() - 2);
            (shortest - 1..=longest + 1).for_each(|lag| scores[lag] = alike(lag).0);
            let top = |lag: usize| scores[lag] >= scores[lag - 1] && scores[lag] > scores[lag + 1];
            let most = (shortest..=longest).filter(|lag| top(*lag)).map(|lag| scores[lag]).fold(0.0, f32::max);
            // Two vibrations look as much alike as one, so the first good one counts.
            if let Some(lag) = (shortest..=longest).find(|lag| top(*lag) && scores[*lag] > most * 0.92) {
                let (a, b, c) = (scores[lag - 1], scores[lag], scores[lag + 1]);
                let middle = (0.5 * (a - c) / (a - 2.0 * b + c).min(-1e-9)).clamp(-0.5, 0.5);
                best = Some((b, (lag as f32 + middle) * self.slow_step as f32));
            }
        }
        let was = self.voiced;
        self.voiced = best.is_some_and(|(score, _)| score > if was { 0.45 } else { 0.65 });
        let Some((_, period)) = best.filter(|_| self.voiced) else { return };
        if !was {
            self.found = [period; 3];
        }
        self.found.rotate_left(1);
        self.found[2] = period;
        // The one in the middle, so a wrong one now and then does no harm.
        let [a, b, c] = self.found;
        self.period = a.max(b).min(a.min(b).max(c));
        if !was {
            self.settle();
        }
    }

    /// Puts the mark where a vibration is strongest.
    fn settle(&mut self) {
        let (mask, half) = (self.input.len() - 1, (self.period / 2.0) as usize);
        let from = self.now.saturating_sub(half * 4);
        let strongest = (from..from + half * 2).max_by(|a, b| self.input[a & mask].abs().total_cmp(&self.input[b & mask].abs()));
        self.mark = strongest.unwrap_or(from) as f32;
    }

    /// Puts one piece into the output.
    fn lay(&mut self) {
        let mask = self.input.len() - 1;
        let now = self.now as f32;
        if !self.voiced {
            // Not all the same, or they'd have a pitch of their own.
            self.period = self.sample_rate * PIECE * (1.0 + 0.3 * self.noise.sample());
        }
        let period = self.period;
        if now - self.mark > period * 6.0 {
            self.mark = now - period * 3.0;
        }
        while self.mark + period * 2.2 <= now {
            self.mark = if self.voiced { self.follow(self.mark + period) } else { self.mark + period };
        }

        let (half, formant) = (self.half(), self.formant.clamp(0.4, 2.5));
        let pitch = if self.voiced { self.pitch.clamp(0.25, 4.0) } else { 1.0 };
        let volume = (formant / pitch).sqrt().min(1.6);
        let near = |i: usize| self.input[i & mask];
        let first = (self.next - half).ceil().max(now) as usize;
        for place in first..=(self.next + half) as usize {
            let away = place as f32 - self.next;
            let from = self.mark + away * formant;
            let whole = from as usize;
            let sample = between([near(whole - 1), near(whole), near(whole + 1), near(whole + 2)], from - whole as f32);
            self.output[place & mask] += sample * (0.5 + 0.5 * (away / half * PI).cos()) * volume;
        }
        self.next = (self.next + period / pitch).max(now);
    }

    /// The place close to `guess` that looks most like where the mark is now.
    fn follow(&self, guess: f32) -> f32 {
        let mask = self.input.len() - 1;
        let (mark, guess, half) = (self.mark as usize, guess as usize, (self.period * 0.5) as usize);
        let (reach, step) = ((self.period / 7.0) as usize, (half / 30).max(1));
        let score = |place: usize| {
            let (mut same, mut all) = (0.0, 1e-9);
            for i in (0..half * 2).step_by(step) {
                let (a, b) = (self.input[(mark - half + i) & mask], self.input[(place - half + i) & mask]);
                same += a * b;
                all += a * a + b * b;
            }
            same / all
        };
        let best = (guess - reach..=guess + reach).step_by(step.div_ceil(3)).map(|place| (score(place), place));
        best.max_by(|a, b| a.0.total_cmp(&b.0)).map_or(guess, |(_, place)| place) as f32
    }
}

/// A steady wave. `next` gives its place, from 0 to 1.
#[derive(Default)]
pub struct Turn(f32);

impl Turn {
    pub fn next(&mut self, hz: f32, sample_rate: f32) -> f32 {
        let now = self.0;
        self.0 = (self.0 + hz / sample_rate).fract();
        now
    }

    pub fn sine(&mut self, hz: f32, sample_rate: f32) -> f32 {
        (self.next(hz, sample_rate) * TAU).sin()
    }

    /// With every overtone, but without those too high for the sample rate.
    pub fn saw(&mut self, hz: f32, sample_rate: f32) -> f32 {
        let step = hz / sample_rate;
        let t = self.next(hz, sample_rate);
        let corner = if t < step {
            let x = t / step;
            2.0 * x - x * x - 1.0
        } else if t > 1.0 - step {
            let x = (t - 1.0) / step;
            x * x + 2.0 * x + 1.0
        } else {
            0.0
        };
        2.0 * t - 1.0 - corner
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{around, loudness, pitch, vowel};

    fn shift(samples: &[f32], rate: f32, pitch: f32, formant: f32) -> Vec<f32> {
        let mut shifter = Shifter::new(rate);
        (shifter.pitch, shifter.formant) = (pitch, formant);
        samples.iter().map(|s| shifter.next(*s)).collect()
    }

    #[test]
    fn it_hears_the_pitch_of_low_and_high_voices() {
        for rate in [16_000.0, 44_100.0, 48_000.0, 96_000.0] {
            for hz in [80.0, 120.0, 210.0, 350.0, 500.0] {
                let heard = pitch(&vowel(hz, rate, 0.5), rate);
                assert!((heard / hz - 1.0).abs() < 0.015, "{hz} at {rate}: {heard}");
            }
        }
    }

    #[test]
    fn the_pitch_moves_and_the_throat_stays() {
        for rate in [16_000.0, 44_100.0, 48_000.0] {
            for (hz, ratio) in [(110.0, 0.6), (110.0, 1.0), (110.0, 1.8), (220.0, 0.5), (220.0, 1.5)] {
                let voice = vowel(hz, rate, 1.0);
                let out = shift(&voice, rate, ratio, 1.0);
                let settled = &out[rate as usize / 5..];
                let heard = pitch(settled, rate);
                assert!((heard / (hz * ratio) - 1.0).abs() < 0.02, "{hz} x {ratio} at {rate}: {heard}");
                assert!(around(settled, 700.0, rate) > around(settled, 1700.0, rate) * 2.0, "{hz} x {ratio}");
                let louder = loudness(settled) / loudness(&voice);
                assert!((0.6..1.5).contains(&louder), "{hz} x {ratio} at {rate}: {louder} times as loud");
            }
        }
    }

    #[test]
    fn a_smaller_throat_rings_higher() {
        let (rate, voice) = (48_000.0, vowel(120.0, 48_000.0, 1.0));
        let out = shift(&voice, rate, 1.0, 1.5);
        let settled = &out[9600..];
        assert!((pitch(settled, rate) / 120.0 - 1.0).abs() < 0.02);
        assert!(around(settled, 1050.0, rate) > around(settled, 650.0, rate) * 1.5, "700 went to 1050");
    }

    #[test]
    fn without_changes_the_voice_only_arrives_later() {
        let voice = vowel(130.0, 48_000.0, 0.6);
        let out = shift(&voice, 48_000.0, 1.0, 1.0);
        let part = &out[19_200..20_160];
        let error = |late: usize| loudness(&part.iter().zip(&voice[19_200 - late..]).map(|(a, b)| a - b).collect::<Vec<_>>()) / loudness(part);
        let best = (0..2400).map(error).fold(f32::MAX, f32::min);
        assert!(best < 0.08, "{best}");
    }

    #[test]
    fn breath_and_silence_have_no_pitch() {
        let mut noise = Noise::new();
        let mut shifter = Shifter::new(48_000.0);
        shifter.pitch = 2.0;
        let voiced = (0..48_000).filter(|_| { shifter.next(noise.sample() * 0.2); shifter.heard().is_some() }).count();
        assert!(voiced < 4800, "{voiced}");
        (0..48_000).for_each(|_| _ = shifter.next(0.0));
        assert!(shifter.heard().is_none());
        assert_eq!(shifter.next(0.0), 0.0);
    }

    #[test]
    fn it_works_for_hours() {
        let mut shifter = Shifter::new(48_000.0);
        shifter.pitch = 1.3;
        let voice = vowel(125.0, 48_000.0, 10.0);
        let out: Vec<_> = voice.iter().map(|s| shifter.next(*s)).collect();
        let (early, late) = (loudness(&out[48_000..96_000]), loudness(&out[430_000..]));
        assert!((early / late - 1.0).abs() < 0.05);
        assert!(shifter.now < shifter.input.len() * 3);
    }

    #[test]
    fn a_room_rings_and_then_goes_quiet() {
        let mut room = Room::new(48_000.0);
        let mut out: Vec<_> = (0..48_000 * 4).map(|i| room.next(if i < 480 { 0.5 } else { 0.0 }, 0.7, 2.0, 0.3)).collect();
        let last = out.split_off(48_000 * 3);
        assert!(loudness(&out[4800..24_000]) > 1e-3);
        assert!(loudness(&last) < loudness(&out[4800..24_000]) * 0.01);
        assert!(out.iter().all(|s| s.abs() < 1.0));
    }

    #[test]
    fn the_vocoder_only_speaks_with_the_voice() {
        let (mut vocoder, mut saw) = (Vocoder::new(48_000.0), Turn::default());
        let voice = vowel(120.0, 48_000.0, 0.5);
        let out: Vec<_> = voice.iter().map(|s| vocoder.next(*s, saw.saw(90.0, 48_000.0))).collect();
        assert!(around(&out[4800..], 700.0, 48_000.0) > around(&out[4800..], 3000.0, 48_000.0) * 3.0);
        let quiet: Vec<_> = (0..24_000).map(|_| vocoder.next(0.0, saw.saw(90.0, 48_000.0))).collect();
        assert!(loudness(&quiet[12_000..]) < 1e-4);
    }
}
