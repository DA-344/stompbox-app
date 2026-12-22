//! For the tests of voice effects.

use crate::{
    Effect,
    voice::{Filter, Noise, Shifter, Turn},
};

/// Someone who says "a": pulses through a throat that rings at 700 and 1200 Hz.
pub fn vowel(hz: f32, rate: f32, seconds: f32) -> Vec<f32> {
    let mut throat = [Filter::default(), Filter::default()];
    throat[0].set(700.0, 8.0, rate);
    throat[1].set(1200.0, 10.0, rate);
    let mut turn = Turn::default();
    let pulse = |saw: f32| if saw > 0.9 { (saw - 0.9) * 20.0 } else { 0.0 };
    let speak = |_| {
        let source = pulse(turn.saw(hz, rate));
        throat[0].band(source) + 0.6 * throat[1].band(source)
    };
    (0..(rate * seconds) as usize).map(speak).collect()
}

/// Puts a sound through an effect, in blocks like the app's.
pub fn play<E: Effect>(sound: &[f32], rate: f32, knobs: &[f32]) -> Vec<f32> {
    let (mut effect, mut out) = (E::new(rate), sound.to_vec());
    out.chunks_mut(240).for_each(|block| effect.process(block, knobs));
    out
}

pub fn loudness(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// How much there is around a frequency.
pub fn around(samples: &[f32], hz: f32, rate: f32) -> f32 {
    let mut filters = [Filter::default(), Filter::default()];
    filters.iter_mut().for_each(|f| f.set(hz, 5.0, rate));
    loudness(&samples.iter().map(|s| filters.iter_mut().fold(*s, |s, f| f.band(s))).collect::<Vec<_>>())
}

/// How high a voice is, in Hz. 0 when it's no voice.
pub fn pitch(samples: &[f32], rate: f32) -> f32 {
    let mut shifter = Shifter::new(rate);
    let mut heard = Vec::new();
    for sample in samples {
        shifter.next(*sample);
        heard.extend(shifter.heard());
    }
    heard.sort_by(f32::total_cmp);
    heard.get(heard.len() / 2).copied().unwrap_or(0.0)
}

/// What every effect has to do. Give it the knobs as (lowest, highest, start), like in `plugin.json`.
pub fn check<E: Effect>(knobs: &[(f32, f32, f32)]) {
    let start: Vec<_> = knobs.iter().map(|k| k.2).collect();
    let voice = vowel(130.0, 48_000.0, 1.0);

    let whole = play::<E>(&voice, 48_000.0, &start);
    let mut effect = E::new(48_000.0);
    let mut parts = voice.clone();
    parts.chunks_mut(97).for_each(|block| effect.process(block, &start));
    assert!(whole.iter().zip(&parts).all(|(a, b)| (a - b).abs() < 1e-3), "small blocks sound different");

    let louder = loudness(&whole[9600..]) / loudness(&voice[9600..]);
    assert!((0.45..2.0).contains(&louder), "{louder} times as loud as the voice");

    // Every combination of knobs at their ends, with a voice, noise that's too loud, and silence.
    let mut noise = Noise::new();
    for ends in 0..1 << knobs.len() {
        let knobs: Vec<_> = knobs.iter().enumerate().map(|(i, k)| if ends >> i & 1 == 0 { k.0 } else { k.1 }).collect();
        for rate in [16_000.0, 48_000.0, 96_000.0] {
            let mut sound = vowel(200.0, rate, 0.4);
            sound.extend((0..(rate * 0.3) as usize).map(|_| noise.sample()));
            let speaking = sound.len();
            sound.extend(vec![0.0; (rate * 0.3) as usize]);
            let out = play::<E>(&sound, rate, &knobs);
            assert!(out.iter().all(|s| s.is_finite() && s.abs() < 4.0), "blows up with {knobs:?} at {rate}");
            assert!(loudness(&out[..speaking]) > 0.005, "silent with {knobs:?} at {rate}");
        }
        let silence = play::<E>(&[0.0; 48_000], 48_000.0, &knobs);
        assert!(loudness(&silence[24_000..]) < 1e-3, "makes noise while nobody speaks, with {knobs:?}");
    }
}
