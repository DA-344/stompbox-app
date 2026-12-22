//! Sounds played over the voice.

use std::{collections::HashMap, sync::Arc};

use rtrb::{Consumer, Producer, RingBuffer};

/// A whole sound in memory, mono.
pub struct Sound {
    pub samples: Vec<f32>,
    pub rate: u32,
}

/// How many can play at once.
const MOST: usize = 32;
/// Stopping takes this many seconds, because cutting a sound off clicks.
const FADE: f32 = 0.008;

struct Voice {
    key: u32,
    sound: Arc<Sound>,
    at: f64,
    step: f64,
    volume: f32,
    /// Goes down to 0 once it's stopping.
    fade: f32,
    stopping: bool,
}

enum Order {
    Play(Voice),
    Stop(u32),
}

/// Starts and stops sounds, from outside the audio thread.
pub struct Player {
    orders: Producer<Order>,
    /// They come back here, so their memory is freed outside the audio thread.
    done: Consumer<Voice>,
    playing: HashMap<u32, String>,
    next: u32,
    rate: f64,
}

/// The audio thread's side.
pub(crate) struct Mixer {
    orders: Consumer<Order>,
    done: Producer<Voice>,
    voices: Vec<Voice>,
    fade: f32,
}

pub(crate) fn player(rate: u32) -> (Player, Mixer) {
    let (orders, received) = RingBuffer::new(MOST * 2);
    // Room for every voice and every order, so giving one back never fails.
    let (finished, done) = RingBuffer::new(MOST * 4);
    (
        Player { orders, done, playing: HashMap::new(), next: 0, rate: rate.into() },
        Mixer { orders: received, done: finished, voices: Vec::with_capacity(MOST), fade: 1.0 / (FADE * rate as f32) },
    )
}

impl Player {
    /// Starts a sound, from the beginning if it was already playing. `pitch` is in semitones, and makes it faster or slower too.
    pub fn play(&mut self, name: &str, sound: Arc<Sound>, volume: f32, pitch: f32) {
        self.stop(Some(name));
        let step = f64::from(sound.rate) / self.rate * f64::from(pitch / 12.0).exp2();
        let voice = Voice { key: self.next, sound, at: 0.0, step, volume, fade: 1.0, stopping: false };
        if self.playing.len() < MOST && self.orders.push(Order::Play(voice)).is_ok() {
            self.playing.insert(self.next, name.to_owned());
            self.next = self.next.wrapping_add(1);
        }
    }

    /// Stops one, or all of them.
    pub fn stop(&mut self, name: Option<&str>) {
        for (key, playing) in &self.playing {
            if name.is_none_or(|name| name == playing) {
                let _ = self.orders.push(Order::Stop(*key));
            }
        }
    }

    /// The names of those that are playing now.
    pub fn playing(&mut self) -> Vec<String> {
        while let Ok(voice) = self.done.pop() {
            self.playing.remove(&voice.key);
        }
        let mut names: Vec<_> = self.playing.values().cloned().collect();
        names.sort();
        names.dedup();
        names
    }
}

impl Mixer {
    /// Fills `out` with everything that's playing.
    pub fn fill(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        while let Ok(order) = self.orders.pop() {
            match order {
                Order::Play(voice) if self.voices.len() < MOST => self.voices.push(voice),
                Order::Play(voice) => drop_later(&mut self.done, voice),
                Order::Stop(key) => self.voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.stopping = true),
            }
        }
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].add_to(out, self.fade) {
                i += 1;
            } else {
                let voice = self.voices.swap_remove(i);
                drop_later(&mut self.done, voice);
            }
        }
    }
}

fn drop_later(done: &mut Producer<Voice>, voice: Voice) {
    if let Err(rtrb::PushError::Full(voice)) = done.push(voice) {
        // Can't happen with this much room. Leaking beats freeing memory here.
        std::mem::forget(voice);
    }
}

impl Voice {
    /// False once it's over.
    fn add_to(&mut self, out: &mut [f32], fade: f32) -> bool {
        let samples = &self.sound.samples;
        for sample in out {
            let i = self.at as usize;
            if i >= samples.len() || self.fade <= 0.0 {
                return false;
            }
            // A curve through the four closest samples.
            let near = |offset: isize| i.checked_add_signed(offset).and_then(|i| samples.get(i)).copied().unwrap_or(0.0);
            let (a, b, c, d) = (near(-1), near(0), near(1), near(2));
            let t = (self.at - i as f64) as f32;
            let curve = b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)));
            *sample += curve * self.volume * self.fade;
            self.at += self.step;
            if self.stopping {
                self.fade -= fade;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, seconds: f32) -> Arc<Sound> {
        let samples = (0..(rate as f32 * seconds) as usize).map(|i| (i as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin());
        Arc::new(Sound { samples: samples.collect(), rate })
    }

    fn crossings(samples: &[f32]) -> usize {
        samples.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count()
    }

    #[test]
    fn it_plays_at_the_right_speed_and_ends() {
        let (mut player, mut mixer) = player(48_000);
        // Recorded at another rate than the output's.
        player.play("a", tone(44_100, 1.0), 0.5, 0.0);
        let mut out = vec![9.0; 48_000];
        out.chunks_mut(240).for_each(|part| mixer.fill(part));
        assert!((439..=441).contains(&crossings(&out)), "{}", crossings(&out));
        assert!((out.iter().fold(0.0f32, |most, s| most.max(s.abs())) - 0.5).abs() < 0.01);
        assert_eq!(player.playing(), ["a"]);
        mixer.fill(&mut out);
        assert!(player.playing().is_empty());
        assert_eq!(mixer.voices.capacity(), MOST);
    }

    #[test]
    fn an_octave_up_is_twice_as_fast() {
        let (mut player, mut mixer) = player(48_000);
        player.play("a", tone(48_000, 1.0), 1.0, 12.0);
        let mut out = vec![0.0; 24_000];
        mixer.fill(&mut out);
        assert!((439..=441).contains(&crossings(&out)));
        mixer.fill(&mut out);
        assert!(player.playing().is_empty());
    }

    #[test]
    fn stopping_fades_and_playing_again_starts_over() {
        let (mut player, mut mixer) = player(48_000);
        let one = Arc::new(Sound { samples: vec![1.0; 48_000], rate: 48_000 });
        player.play("a", one.clone(), 1.0, 0.0);
        player.play("b", one.clone(), 0.25, 0.0);
        let mut out = [0.0; 480];
        mixer.fill(&mut out);
        assert_eq!(out[100], 1.25);
        player.play("a", one.clone(), 1.0, 0.0);
        mixer.fill(&mut out);
        assert!(out.windows(2).skip(4).all(|w| (w[0] - w[1]).abs() < 0.01), "no clicks");
        assert_eq!(out[479], 1.25);
        player.stop(None);
        mixer.fill(&mut out);
        assert_eq!(out[479], 0.0);
        assert!(player.playing().is_empty());
        assert_eq!(Arc::strong_count(&one), 1);
    }

    #[test]
    fn too_many_sounds_are_ignored() {
        let (mut player, mut mixer) = player(48_000);
        let one = Arc::new(Sound { samples: vec![0.1; 48_000], rate: 48_000 });
        (0..100).for_each(|i| player.play(&i.to_string(), one.clone(), 1.0, 0.0));
        mixer.fill(&mut [0.0; 100]);
        assert_eq!(player.playing().len(), MOST);
    }
}
