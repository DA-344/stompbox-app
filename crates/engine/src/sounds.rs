//! Sounds played over the voice.

use std::{collections::HashMap, sync::Arc};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::noise::curve;

/// A whole sound in memory, mono.
pub struct Sound {
    pub samples: Vec<f32>,
    pub rate: u32,
}

/// How many can play at once.
const MOST: usize = 32;
/// Stopping takes this many seconds, because cutting a sound off clicks.
const FADE: f32 = 0.008;

/// How to play a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct How {
    pub volume: f32,
    /// In semitones. Makes it faster or slower too.
    pub pitch: f32,
    /// Starts again when it ends, until it's stopped.
    pub looped: bool,
    /// Over itself, if it was already playing.
    pub overlap: bool,
    /// Nobody hears the other sounds meanwhile. They go on.
    pub mute_others: bool,
    /// The same for the voice.
    pub mute_voice: bool,
}

impl Default for How {
    fn default() -> Self {
        Self { volume: 1.0, pitch: 0.0, looped: false, overlap: false, mute_others: false, mute_voice: false }
    }
}

struct Voice {
    key: u32,
    sound: Arc<Sound>,
    at: f64,
    step: f64,
    how: How,
    /// Goes down to 0 when it stops, pauses, or another one wants to be alone.
    fade: f32,
    stopping: bool,
    paused: bool,
}

enum Order {
    Play(Voice),
    Stop(u32),
    /// Pauses it, or goes on.
    Pause(u32),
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
    /// Starts a sound, from the beginning if it was already playing.
    pub fn play(&mut self, name: &str, sound: Arc<Sound>, how: How) {
        if !how.overlap {
            self.stop(Some(name));
        }
        let step = f64::from(sound.rate) / self.rate * f64::from(how.pitch / 12.0).exp2();
        let voice = Voice { key: self.next, sound, at: 0.0, step, how, fade: 1.0, stopping: false, paused: false };
        if self.playing.len() < MOST && self.orders.push(Order::Play(voice)).is_ok() {
            self.playing.insert(self.next, name.to_owned());
            self.next = self.next.wrapping_add(1);
        }
    }

    /// Pauses a sound, or goes on with it.
    pub fn pause(&mut self, name: &str) {
        for (key, _) in self.playing.iter().filter(|(_, playing)| *playing == name) {
            let _ = self.orders.push(Order::Pause(*key));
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
    /// Fills `out` with everything that's playing. Says whether the voice should be silent.
    pub fn fill(&mut self, out: &mut [f32]) -> bool {
        out.fill(0.0);
        while let Ok(order) = self.orders.pop() {
            match order {
                Order::Play(voice) if self.voices.len() < MOST => self.voices.push(voice),
                Order::Play(voice) => drop_later(&mut self.done, voice),
                Order::Stop(key) => self.voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.stopping = true),
                Order::Pause(key) => self.voices.iter_mut().filter(|v| v.key == key).for_each(|v| v.paused = !v.paused),
            }
        }
        let active = |v: &&Voice| !v.stopping && !v.paused;
        // The newest one that wants to be alone.
        let alone = self.voices.iter().filter(active).filter(|v| v.how.mute_others).map(|v| v.key).max();
        let mute_voice = self.voices.iter().filter(active).any(|v| v.how.mute_voice);
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].add_to(out, self.fade, alone) {
                i += 1;
            } else {
                let voice = self.voices.swap_remove(i);
                drop_later(&mut self.done, voice);
            }
        }
        mute_voice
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
    fn add_to(&mut self, out: &mut [f32], fade: f32, alone: Option<u32>) -> bool {
        let samples = &self.sound.samples;
        let silent = self.stopping || self.paused || alone.is_some_and(|key| key != self.key);
        for sample in out {
            if self.fade <= 0.0 && self.stopping {
                return false;
            }
            if self.fade <= 0.0 && self.paused {
                return true;
            }
            if self.at >= samples.len() as f64 {
                if !self.how.looped || samples.is_empty() {
                    return false;
                }
                self.at %= samples.len() as f64;
            }
            let i = self.at as usize;
            // The four closest samples.
            let near = |offset: isize| i.checked_add_signed(offset).and_then(|i| samples.get(i)).copied().unwrap_or(0.0);
            *sample += curve([near(-1), near(0), near(1), near(2)], self.at.fract() as f32) * self.how.volume * self.fade;
            self.at += self.step;
            self.fade = if silent { (self.fade - fade).max(0.0) } else { (self.fade + fade).min(1.0) };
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
        player.play("a", tone(44_100, 1.0), How { volume: 0.5, ..How::default() });
        let mut out = vec![9.0; 48_000];
        out.chunks_mut(240).for_each(|part| _ = mixer.fill(part));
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
        player.play("a", tone(48_000, 1.0), How { pitch: 12.0, ..How::default() });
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
        player.play("a", one.clone(), How::default());
        player.play("b", one.clone(), How { volume: 0.25, ..How::default() });
        let mut out = [0.0; 480];
        mixer.fill(&mut out);
        assert_eq!(out[100], 1.25);
        player.play("a", one.clone(), How::default());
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
        (0..100).for_each(|i| player.play(&i.to_string(), one.clone(), How::default()));
        mixer.fill(&mut [0.0; 100]);
        assert_eq!(player.playing().len(), MOST);
    }

    #[test]
    fn sounds_loop_pause_overlap_and_silence_each_other() {
        let (mut player, mut mixer) = player(48_000);
        let sound = |level| Arc::new(Sound { samples: vec![level; 1000], rate: 48_000 });
        let end = |mixer: &mut Mixer| {
            let mut out = [0.0; 4000];
            let mute_voice = mixer.fill(&mut out);
            ((out[3500] * 100.0).round() / 100.0, mute_voice)
        };
        let how = How { looped: true, ..How::default() };
        player.play("a", sound(0.1), how);
        assert_eq!(end(&mut mixer), (0.1, false), "goes on after its end");
        player.play("a", sound(0.1), how);
        assert_eq!(end(&mut mixer).0, 0.1, "starts over");
        player.play("a", sound(0.1), How { overlap: true, ..how });
        assert_eq!(end(&mut mixer).0, 0.2);
        player.pause("a");
        assert_eq!(end(&mut mixer).0, 0.0);
        assert_eq!(player.playing(), ["a"], "still there");
        player.pause("a");
        assert_eq!(end(&mut mixer).0, 0.2);
        player.play("b", sound(0.5), How { mute_others: true, mute_voice: true, ..how });
        assert_eq!(end(&mut mixer), (0.5, true));
        player.pause("b");
        assert_eq!(end(&mut mixer), (0.2, false));
        player.stop(Some("a"));
        player.stop(Some("b"));
        assert_eq!(end(&mut mixer), (0.0, false));
        assert!(player.playing().is_empty(), "stopping works while it's paused");
    }
}
