//! With the driver installed: cargo test -p cable -- --ignored --test-threads 1

use std::{
    sync::{Arc, Mutex, atomic::Ordering::Relaxed},
    thread,
    time::{Duration, Instant},
};

use cpal::{
    BufferSize, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use engine::{Chains, How, Live, Pick, Sound, Switches};
use listen::{Listening, Target};

const VOLUME: f32 = 0.01;

/// How loud the others hear a sound, and how loud a screen recording does.
fn heard(hidden: bool) -> (f32, f32) {
    let cable = cable::find().unwrap().expect("the driver isn't installed");
    let mic = cpal::default_host().input_devices().unwrap().find(|d| d.id().unwrap().id() == cable.mic).unwrap();
    let others = Arc::new(Mutex::new(Vec::new()));
    let record = {
        let others = others.clone();
        move |data: &[f32], _: &_| others.lock().unwrap().extend(data.iter().step_by(2))
    };
    let config = StreamConfig { channels: 2, sample_rate: 48_000, buffer_size: BufferSize::Default };
    let input = mic.build_input_stream(config, record, |_| {}, None).unwrap();
    input.play().unwrap();

    let switches = Arc::new(Switches::default());
    // Only the sound, not what the microphone hears.
    switches.voice.set(0.0);
    switches.hear_sounds.store(false, Relaxed);
    let live = Live::new(Pick::Default, Pick::Id(&cable.speaker)).unwrap();
    let live = if hidden { live.hidden() } else { live };
    let mut running = live.start(Chains::default(), switches, None).unwrap();
    let samples = (0..48_000).map(|i| (i as f32 / 48.0 * std::f32::consts::TAU).sin() * VOLUME).collect();
    running.player.play("tone", Arc::new(Sound { samples, rate: 48_000 }), How { looped: true, ..How::default() });

    // Copies the sound the same way as Discord.
    let listening = Listening::start(Target::Program(std::process::id())).unwrap();
    let (mut taps, mut recorded) = (Vec::new(), Vec::new());
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        taps.extend(listening.taps());
        for tap in &mut taps {
            recorded.extend(std::iter::from_fn(|| tap.pop().ok()));
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!running.lost());
    let loudest = |all: &[f32]| all[all.len().saturating_sub(48_000)..].iter().fold(0.0_f32, |most, s| most.max(s.abs()));
    (loudest(&others.lock().unwrap()), loudest(&recorded))
}

#[test]
#[ignore = "needs the driver and a microphone"]
fn a_screen_recording_does_not_hear_the_voice() {
    let (others, recorded) = heard(false);
    println!("normally: others {others}, recording {recorded}");
    assert!(others > VOLUME * 0.8 && recorded > VOLUME * 0.8, "the recording works");
    let (others, recorded) = heard(true);
    println!("hidden: others {others}, recording {recorded}");
    assert!(others > VOLUME * 0.8, "the others still hear it");
    assert!(recorded < VOLUME * 0.01, "the recording doesn't");
}
