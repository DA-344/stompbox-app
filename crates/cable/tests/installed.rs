//! With the driver installed: cargo test -p cable -- --ignored --test-threads 1

use std::{
    f32::consts::TAU,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use cpal::{
    BufferSize, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use windows::{
    Win32::{
        Media::Audio::*,
        System::Com::{CLSCTX_ALL, CoCreateInstance},
    },
    core::HSTRING,
};

const CONFIG: StreamConfig = StreamConfig { channels: 2, sample_rate: 48_000, buffer_size: BufferSize::Default };

#[test]
#[ignore = "needs the driver"]
fn what_goes_into_the_speaker_comes_out_of_the_mic() {
    let cable = cable::find().unwrap().expect("the driver isn't installed");
    let host = cpal::default_host();
    let speaker = host.output_devices().unwrap().find(|d| d.id().unwrap().id() == cable.speaker).unwrap();
    let mic = host.input_devices().unwrap().find(|d| d.id().unwrap().id() == cable.mic).unwrap();

    let mut frame = 0;
    let play = move |data: &mut [f32], _: &_| {
        for out in data.chunks_mut(2) {
            out.fill((frame as f32 / 48.0 * TAU).sin() * 0.5); // 1 kHz
            frame = (frame + 1) % 48_000;
        }
    };
    let heard = Arc::new(Mutex::new(Vec::new()));
    let record = {
        let heard = heard.clone();
        move |data: &[f32], _: &_| heard.lock().unwrap().extend(data.iter().step_by(2))
    };
    // Gaps are normal while starting, but not after that.
    let start = Instant::now();
    let failed = move |e: cpal::Error| {
        assert!(e.kind() == cpal::ErrorKind::Xrun && start.elapsed() < Duration::from_secs(1), "{e} after {:?}", start.elapsed());
    };
    let input = mic.build_input_stream(CONFIG, record, failed, None).unwrap();
    let output = speaker.build_output_stream(CONFIG, play, failed, None).unwrap();
    input.play().unwrap();
    output.play().unwrap();
    thread::sleep(Duration::from_secs(3));
    drop((input, output));

    // The last second, once everything is running. How much of it is a 1 kHz tone?
    let heard = heard.lock().unwrap();
    println!("{} samples, loudest {}", heard.len(), heard.iter().fold(0.0_f32, |a, b: &f32| a.max(b.abs())));
    let last = &heard[heard.len() - 48_000..];
    let (mut a, mut b, mut total) = (0.0_f32, 0.0_f32, 0.0_f32);
    for (i, sample) in last.iter().enumerate() {
        let angle = i as f32 / 48.0 % 1.0 * TAU;
        a += sample * angle.cos();
        b += sample * angle.sin();
        total += sample * sample;
    }
    let loudness = 2.0 * a.hypot(b) / last.len() as f32;
    let clean = 2.0 * (a * a + b * b) / last.len() as f32 / total;
    println!("loudness {loudness} of 0.5, {:.2}% clean", clean * 100.0);
    assert!((loudness - 0.5).abs() < 0.05 && clean > 0.99);
}

#[test]
#[ignore = "needs the driver"]
fn discord_and_a_game_can_listen_at_once() {
    // Already installed, so this only gets it ready.
    cable::find().unwrap().expect("the driver isn't installed");
    let cable = cable::install().unwrap();
    // Some apps ask for the raw sound, others for the normal one.
    let listen = |options| unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let app: IAudioClient2 = all.GetDevice(&HSTRING::from(&cable.mic))?.Activate(CLSCTX_ALL, None)?;
        app.SetClientProperties(&AudioClientProperties {
            cbSize: size_of::<AudioClientProperties>() as u32,
            Options: options,
            ..Default::default()
        })?;
        app.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 10_000_000, 0, app.GetMixFormat()?, None)?;
        app.Start()?;
        windows::core::Result::Ok(app)
    };
    for (one, other) in [(AUDCLNT_STREAMOPTIONS_RAW, AUDCLNT_STREAMOPTIONS_NONE), (AUDCLNT_STREAMOPTIONS_NONE, AUDCLNT_STREAMOPTIONS_RAW)] {
        let first = listen(one).unwrap();
        let second = listen(other).unwrap();
        drop((first, second));
        thread::sleep(Duration::from_millis(400));
    }
}

#[test]
#[ignore = "needs the driver"]
fn the_default_microphone_changes_and_comes_back() {
    let default = || cpal::default_host().default_input_device().unwrap().id().unwrap().id().to_owned();
    let cable = cable::find().unwrap().expect("the driver isn't installed");
    let before = default();
    assert_ne!(before, cable.mic);
    let switched = cable::Switched::to(&cable).unwrap();
    assert_eq!(default(), cable.mic);
    // As if the app died, and was started again.
    std::mem::forget(switched);
    cable::restore().unwrap();
    assert_eq!(default(), before);
}
