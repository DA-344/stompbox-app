//! The mixing desk: what happens to the voice and the sounds on their way to the others and to the user's ears.

use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

use crate::{
    Chains, SOURCES,
    noise::{Cleaner, Gate},
    shared::Shared,
    sounds::Mixer,
};

/// A number that can be changed from anywhere while it plays.
pub struct Value(AtomicU32);

impl Value {
    fn new(value: f32) -> Self {
        Self(AtomicU32::new(value.to_bits()))
    }

    pub fn set(&self, value: f32) {
        self.0.store(value.to_bits(), Relaxed);
    }

    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
}

/// Can be changed from anywhere while it plays.
pub struct Switches {
    pub effects: AtomicBool,
    /// Nobody else hears anything, sounds included.
    pub muted: AtomicBool,
    /// The user hears their own voice.
    pub monitor: AtomicBool,
    /// The user hears the sounds they play.
    pub hear_sounds: AtomicBool,
    /// A beep instead of the voice.
    pub bleep: AtomicBool,
    /// Volumes, where 1 leaves it as it is.
    pub mic: Value,
    pub voice: Value,
    pub sounds: Value,
    pub headphones: Value,
    pub out: Value,
    /// How much of other programs goes along. The user hears those already, so only the others get it.
    pub shared: Value,
    /// Nobody hears the voice meanwhile.
    pub shared_alone: AtomicBool,
    /// What's quieter than this, from 0 to 1, isn't let through.
    pub gate: Value,
    /// How much noise to take out, from 0 to 1.
    pub clean: Value,
    /// Whether each of [`Chains`] is kept from the others. The user still hears what they asked for.
    pub cut: [AtomicBool; SOURCES],
}

impl Default for Switches {
    fn default() -> Self {
        let full = || Value::new(1.0);
        Self {
            effects: true.into(),
            muted: false.into(),
            monitor: false.into(),
            hear_sounds: true.into(),
            bleep: false.into(),
            mic: full(),
            voice: full(),
            sounds: full(),
            headphones: full(),
            out: full(),
            shared: Value::new(0.0),
            shared_alone: false.into(),
            gate: Value::new(0.0),
            clean: Value::new(0.0),
            cut: Default::default(),
        }
    }
}

/// How loud everything was for a moment, from 0 to 1.
#[derive(Clone, Copy)]
pub struct Level {
    /// The microphone.
    pub before: f32,
    /// What the others hear.
    pub after: f32,
    pub voice: f32,
    pub sounds: f32,
    pub headphones: f32,
    /// Other programs. Part of `sounds` too.
    pub shared: f32,
}

/// Goes to a new volume little by little, because jumping there clicks.
struct Fader(f32);

impl Fader {
    fn apply(&mut self, samples: &mut [f32], to: f32) {
        let step = (to - self.0) / samples.len().max(1) as f32;
        for sample in samples {
            self.0 += step;
            *sample *= self.0;
        }
        self.0 = to;
    }
}

const BEEP: f32 = 1000.0;
const BEEP_VOLUME: f32 = 0.25;

pub(crate) struct Desk {
    rate: f32,
    mixer: Mixer,
    shared: Shared,
    cleaner: Cleaner,
    gate: Gate,
    faders: [Fader; 9],
    /// How much of the beep there is, and where its wave is.
    beep: f32,
    turn: f32,
    sounds: Vec<f32>,
    others: Vec<f32>,
    ears: Vec<f32>,
}

impl Desk {
    /// `most` is the biggest part `process` will get.
    pub fn new(rate: u32, mixer: Mixer, shared: Shared, switches: &Switches, most: usize) -> Self {
        let start = [&switches.mic, &switches.voice, &switches.sounds, &switches.out].map(|v| Fader(v.get()));
        let [mic, voice, sounds, out] = start;
        Self {
            rate: rate as f32,
            mixer,
            shared,
            cleaner: Cleaner::new(rate),
            gate: Gate::default(),
            faders: [mic, voice, sounds, out, Fader(0.0), Fader(0.0), Fader(0.0), Fader(1.0), Fader(1.0)],
            beep: 0.0,
            turn: 0.0,
            sounds: vec![0.0; most],
            others: vec![0.0; most],
            ears: vec![0.0; most],
        }
    }

    /// Every source goes through its own pedals. Turns what the microphone heard into what the others hear. Also gives what the user hears.
    pub fn process(&mut self, voice: &mut [f32], chains: &mut Chains, switches: &Switches) -> (Level, &[f32]) {
        let [chain, sounds_chain, shared_chain] = chains;
        let on = |switch: &AtomicBool| if switch.load(Relaxed) { 1.0 } else { 0.0 };
        let [mic, own, all_sounds, out, monitor, hear, share, voice_out, sounds_out] = &mut self.faders;

        mic.apply(voice, switches.mic.get());
        voice.iter_mut().for_each(|s| *s = s.clamp(-1.0, 1.0));
        let before = loudest(voice);
        self.cleaner.process(voice, switches.clean.get());
        self.gate.process(voice, switches.gate.get());
        if switches.effects.load(Relaxed) {
            chain.process(voice);
        }

        let sounds = &mut self.sounds[..voice.len()];
        let mute_voice = self.mixer.fill(sounds) || switches.shared_alone.load(Relaxed);
        sounds_chain.process(sounds);
        // Also when nobody gets it, so it doesn't pile up.
        let others = &mut self.others[..voice.len()];
        self.shared.fill(others);
        shared_chain.process(others);
        let [voice_cut, sounds_cut, shared_cut] = switches.cut.each_ref().map(|cut| 1.0 - on(cut));
        share.apply(others, switches.shared.get() * switches.sounds.get() * shared_cut);
        own.apply(voice, if mute_voice { 0.0 } else { switches.voice.get() });
        all_sounds.apply(sounds, switches.sounds.get());

        // The beep is what covers a word, so nothing turns it down but the volume for the others.
        let (to, step) = (on(&switches.bleep), 1.0 / (0.004 * self.rate));
        if to > 0.0 || self.beep > 0.0 {
            for sample in &mut *voice {
                self.beep = if to > self.beep { (self.beep + step).min(to) } else { (self.beep - step).max(to) };
                self.turn = (self.turn + BEEP / self.rate).fract();
                *sample = *sample * (1.0 - self.beep) + (self.turn * TAU).sin() * BEEP_VOLUME * self.beep;
            }
        }
        let (voice_level, shared) = (loudest(voice), loudest(others));
        let sounds_level = loudest(sounds).max(shared);

        let ears = &mut self.ears[..voice.len()];
        let headphones = switches.headphones.get();
        ears.copy_from_slice(voice);
        monitor.apply(ears, on(&switches.monitor) * headphones);
        // Its own copy would need a third buffer, so it follows the fader by hand.
        let (from, to) = (hear.0, on(&switches.hear_sounds) * headphones);
        hear.0 = to;
        let length = sounds.len() as f32;
        for (i, (ear, sound)) in ears.iter_mut().zip(&*sounds).enumerate() {
            *ear = (*ear + sound * (from + (to - from) * (i + 1) as f32 / length)).clamp(-1.0, 1.0);
        }

        voice_out.apply(voice, voice_cut);
        sounds_out.apply(sounds, sounds_cut);
        voice.iter_mut().zip(&*sounds).zip(&*others).for_each(|((voice, sound), other)| *voice += sound + other);
        out.apply(voice, if switches.muted.load(Relaxed) { 0.0 } else { switches.out.get() });
        voice.iter_mut().for_each(|s| *s = s.clamp(-1.0, 1.0));
        let level = Level { before, after: loudest(voice), voice: voice_level, sounds: sounds_level, headphones: loudest(ears), shared };
        (level, ears)
    }
}

pub(crate) fn loudest(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, sample| most.max(sample.abs()))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::{
        shared::{Sharer, shared},
        sounds::{How, Player, Sound, player},
    };

    const RATE: u32 = 48_000;

    fn desk(switches: &Switches) -> (Player, Desk) {
        let (player, _, desk) = desk_to_share(switches);
        (player, desk)
    }

    fn desk_to_share(switches: &Switches) -> (Player, Sharer, Desk) {
        let (player, mixer) = player(RATE);
        let (sharer, shared) = shared(RATE, RATE);
        (player, sharer, Desk::new(RATE, mixer, shared, switches, 480))
    }

    /// What the others and the user hear in the end, for a voice that stays the same.
    fn settled(desk: &mut Desk, switches: &Switches, voice: f32) -> (f32, f32) {
        let mut result = (0.0, 0.0);
        for _ in 0..200 {
            let mut part = [voice; 240];
            let ear = desk.process(&mut part, &mut Chains::default(), switches).1[239];
            result = (part[239], ear);
        }
        result
    }

    #[test]
    fn every_volume_turns_down_its_own_part() {
        let switches = Switches::default();
        let (mut player, mut desk) = desk(&switches);
        assert_eq!(settled(&mut desk, &switches, 0.5), (0.5, 0.0), "untouched, and only for the others");
        player.play("a", Arc::new(Sound { samples: vec![0.2; 48_000], rate: RATE }), How { looped: true, ..How::default() });
        let near = |(a, b): (f32, f32), (c, d): (f32, f32)| assert!((a - c).abs() < 1e-4 && (b - d).abs() < 1e-4, "{a} {b}, not {c} {d}");
        near(settled(&mut desk, &switches, 0.5), (0.7, 0.2));
        switches.monitor.store(true, Relaxed);
        near(settled(&mut desk, &switches, 0.5), (0.7, 0.7));
        switches.headphones.set(0.5);
        near(settled(&mut desk, &switches, 0.5), (0.7, 0.35));
        switches.hear_sounds.store(false, Relaxed);
        near(settled(&mut desk, &switches, 0.5), (0.7, 0.25));
        switches.sounds.set(0.5);
        near(settled(&mut desk, &switches, 0.5), (0.6, 0.25));
        switches.voice.set(0.5);
        near(settled(&mut desk, &switches, 0.5), (0.35, 0.125));
        switches.mic.set(1.5);
        near(settled(&mut desk, &switches, 0.4), (0.4, 0.15));
        switches.out.set(0.5);
        near(settled(&mut desk, &switches, 0.4), (0.2, 0.15));
        switches.muted.store(true, Relaxed);
        near(settled(&mut desk, &switches, 0.4), (0.0, 0.15));
    }

    #[test]
    fn only_the_others_hear_other_programs() {
        let switches = Switches::default();
        switches.monitor.store(true, Relaxed);
        let (_player, mut sharer, mut desk) = desk_to_share(&switches);
        let (mut program, from) = rtrb::RingBuffer::new(1 << 20);
        sharer.add(from);
        let mut settled = |desk: &mut Desk, voice: f32| {
            let mut result = (0.0, 0.0);
            for _ in 0..200 {
                (0..240).for_each(|_| program.push(0.2).unwrap());
                let mut part = [voice; 240];
                let ear = desk.process(&mut part, &mut Chains::default(), &switches).1[239];
                result = (part[239], ear);
            }
            result
        };
        let near = |(a, b): (f32, f32), (c, d): (f32, f32)| assert!((a - c).abs() < 1e-3 && (b - d).abs() < 1e-3, "{a} {b}, not {c} {d}");
        near(settled(&mut desk, 0.5), (0.5, 0.5));
        switches.shared.set(1.0);
        near(settled(&mut desk, 0.5), (0.7, 0.5));
        switches.shared_alone.store(true, Relaxed);
        near(settled(&mut desk, 0.5), (0.2, 0.0));
    }

    #[test]
    fn what_is_cut_only_reaches_the_user() {
        let switches = Switches::default();
        switches.monitor.store(true, Relaxed);
        let (mut player, mut desk) = desk(&switches);
        player.play("a", Arc::new(Sound { samples: vec![0.2; 48_000], rate: RATE }), How { looped: true, ..How::default() });
        let near = |(a, b): (f32, f32), (c, d): (f32, f32)| assert!((a - c).abs() < 1e-4 && (b - d).abs() < 1e-4, "{a} {b}, not {c} {d}");
        switches.cut[1].store(true, Relaxed);
        near(settled(&mut desk, &switches, 0.5), (0.5, 0.7));
        switches.cut[0].store(true, Relaxed);
        near(settled(&mut desk, &switches, 0.5), (0.0, 0.7));
        switches.cut[1].store(false, Relaxed);
        near(settled(&mut desk, &switches, 0.5), (0.2, 0.7));
    }

    #[test]
    fn every_source_has_its_own_pedals() {
        // A plugin that turns everything into its knob.
        let wasm = wat::parse_str(
            r#"(module (memory (export "memory") 1)
                (func (export "stompbox_new") (param f32) (result i32) (i32.const 0))
                (func (export "stompbox_process") (param i32 i32 i32) (local i32)
                    (loop
                        (f32.store (i32.mul (local.get 3) (i32.const 4)) (f32.load offset=1024 (i32.const 0)))
                        (local.set 3 (i32.add (local.get 3) (i32.const 1)))
                        (br_if 0 (i32.lt_u (local.get 3) (local.get 1))))))"#,
        );
        let (wasm, host) = (wasm.unwrap(), plugin_host::Host::new().unwrap());
        let switches = Switches::default();
        switches.shared.set(1.0);
        let (_player, mut desk) = desk(&switches);
        let mut chains = Chains::default();
        let mut hears = |chains: &mut Chains| {
            let mut part = [0.5; 240];
            (0..20).for_each(|_| {
                part.fill(0.5);
                desk.process(&mut part, chains, &switches);
            });
            part[239]
        };
        assert!((hears(&mut chains) - 0.5).abs() < 1e-4);
        for (source, value, all) in [(1, 0.125, 0.625), (2, 0.0625, 0.6875), (0, 0.25, 0.4375)] {
            chains[source].add(host.load(&wasm, RATE as f32).unwrap(), crate::Controls::new(&[value]));
            let heard = hears(&mut chains);
            assert!((heard - all).abs() < 1e-4, "{heard}, not {all}");
        }
    }

    #[test]
    fn changes_dont_click() {
        let switches = Switches::default();
        let (_player, mut desk) = desk(&switches);
        settled(&mut desk, &switches, 0.8);
        switches.muted.store(true, Relaxed);
        let mut part = [0.8; 240];
        desk.process(&mut part, &mut Chains::default(), &switches);
        assert!(part[0] > 0.79 && part.windows(2).all(|w| (w[0] - w[1]).abs() < 0.01) && part[239].abs() < 1e-4);
    }

    #[test]
    fn the_beep_covers_the_voice() {
        let switches = Switches::default();
        let (_player, mut desk) = desk(&switches);
        switches.bleep.store(true, Relaxed);
        settled(&mut desk, &switches, 0.9);
        let mut part = [0.9; 480];
        desk.process(&mut part, &mut Chains::default(), &switches);
        let middle = part.iter().sum::<f32>() / 480.0;
        assert!(middle.abs() < 0.01 && (loudest(&part) - BEEP_VOLUME).abs() < 0.01, "nothing of the voice is left");
        switches.bleep.store(false, Relaxed);
        assert_eq!(settled(&mut desk, &switches, 0.9).0, 0.9);
    }

    #[test]
    fn a_sound_can_silence_the_voice() {
        let switches = Switches::default();
        let (mut player, mut desk) = desk(&switches);
        let sound = Arc::new(Sound { samples: vec![0.2; 48_000], rate: RATE });
        player.play("a", sound, How { looped: true, mute_voice: true, ..How::default() });
        assert!((settled(&mut desk, &switches, 0.5).0 - 0.2).abs() < 1e-4);
        player.stop(None);
        assert_eq!(settled(&mut desk, &switches, 0.5).0, 0.5);
    }
}
