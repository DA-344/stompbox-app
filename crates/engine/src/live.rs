use std::error::Error;

use cpal::{
    BufferSize, Device, ErrorKind, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, RingBuffer};

use crate::Chain;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Names of the microphones and outputs.
pub fn devices() -> Result<(Vec<String>, Vec<String>)> {
    let host = cpal::default_host();
    Ok((host.input_devices()?.map(|d| name(&d)).collect(), host.output_devices()?.map(|d| name(&d)).collect()))
}

fn name(device: &Device) -> String {
    device.description().map(|d| d.name().to_owned()).unwrap_or_else(|_| "Unknown device".into())
}

/// Which microphone or output to use.
#[derive(Clone, Copy)]
pub enum Pick<'a> {
    Default,
    /// The first with this in its name.
    Named(&'a str),
    /// Windows' id for it.
    Id(&'a str),
}

fn pick(mut all: impl Iterator<Item = Device>, default: Option<Device>, wanted: Pick, kind: &str) -> Result<Device> {
    let mut with_id = |id: &str| all.find(|d| d.id().is_ok_and(|i| i.id() == id)).ok_or_else(|| format!("that {kind} is gone").into());
    match wanted {
        // Looked up by id, because cpal's default device moves along when Windows' default changes. While Stompbox is
        // the default microphone, it would listen to itself.
        Pick::Default => with_id(default.ok_or_else(|| format!("Windows has no default {kind}"))?.id()?.id()),
        Pick::Id(id) => with_id(id),
        Pick::Named(wanted) => all
            .find(|d| name(d).to_lowercase().contains(&wanted.to_lowercase()))
            .ok_or_else(|| format!("there is no {kind} with {wanted:?} in its name").into()),
    }
}

/// A microphone picked but not started, so the pedals can be loaded at its sample rate.
pub struct Live {
    mic: Device,
    out: Device,
    mic_config: StreamConfig,
}

impl Live {
    pub fn new(mic: Pick, out: Pick) -> Result<Self> {
        let host = cpal::default_host();
        let mic = pick(host.input_devices()?, host.default_input_device(), mic, "microphone")?;
        let out = pick(host.output_devices()?, host.default_output_device(), out, "output")?;
        let config = mic.default_input_config()?;
        if config.sample_format() != SampleFormat::F32 {
            return Err(format!("{} uses an unusual format, {}", name(&mic), config.sample_format()).into());
        }
        Ok(Self { mic, out, mic_config: config.into() })
    }

    pub fn mic(&self) -> String {
        name(&self.mic)
    }

    pub fn mic_is(&self, id: &str) -> bool {
        self.mic.id().is_ok_and(|mic| mic.id() == id)
    }

    pub fn out(&self) -> String {
        name(&self.out)
    }

    pub fn sample_rate(&self) -> u32 {
        self.mic_config.sample_rate
    }

    /// Plays the microphone through the pedals until the returned streams are dropped.
    pub fn start(self, mut chain: Chain) -> Result<(Stream, Stream)> {
        let rate = self.sample_rate() as usize;
        let (mut ready, waiting) = RingBuffer::new(rate / 2);
        let mut playback = Playback::new(waiting, rate / 50);
        let failed = |e: cpal::Error| {
            // A short gap in the sound, normal while starting. `Playback` recovers from it.
            if e.kind() != ErrorKind::Xrun {
                eprintln!("Audio problem: {e}");
            }
        };

        let mic_channels = self.mic_config.channels as usize;
        let mut mono = Vec::with_capacity(rate);
        let input = self.mic.build_input_stream(
            self.mic_config,
            move |data: &[f32], _: &_| {
                // One second at a time at most, so `mono` never has to grow here.
                for part in data.chunks(rate * mic_channels) {
                    mono.clear();
                    mono.extend(part.chunks(mic_channels).map(|frame| frame.iter().sum::<f32>() / mic_channels as f32));
                    chain.process(&mut mono);
                    // When the output has stopped listening there's no room. Those samples are dropped.
                    for &sample in &mono {
                        let _ = ready.push(sample);
                    }
                }
            },
            failed,
            None,
        )?;

        let channels = self.out.default_output_config()?.channels();
        // The microphone's rate: Windows converts it to the output's.
        let config = StreamConfig { channels, sample_rate: self.sample_rate(), buffer_size: BufferSize::Default };
        let output = self.out.build_output_stream(
            config,
            move |data: &mut [f32], _: &_| playback.fill(data, channels as usize),
            failed,
            None,
        )?;
        input.play()?;
        output.play()?;
        Ok((input, output))
    }
}

/// Keeps a little sound in reserve, because the two devices don't run in step.
struct Playback {
    waiting: Consumer<f32>,
    reserve: usize,
    playing: bool,
}

impl Playback {
    fn new(waiting: Consumer<f32>, reserve: usize) -> Self {
        Self { waiting, reserve, playing: false }
    }

    fn fill(&mut self, out: &mut [f32], channels: usize) {
        let frames = out.len() / channels;
        let available = self.waiting.slots();
        // Too far behind: skip ahead, or the delay would stay.
        if available > frames + self.reserve * 4
            && let Ok(old) = self.waiting.read_chunk(available - frames - self.reserve)
        {
            old.commit_all();
        }
        self.playing |= available >= frames + self.reserve;
        for frame in out.chunks_mut(channels) {
            let sample = if self.playing { self.waiting.pop().ok() } else { None };
            // Ran out: build up the reserve again before going on.
            self.playing = sample.is_some();
            frame.fill(sample.unwrap_or(0.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_waits_for_a_reserve_and_never_falls_far_behind() {
        let (mut mic, waiting) = RingBuffer::new(1000);
        let mut playback = Playback::new(waiting, 20);
        let mut out = [9.0; 20];

        (1..=20).for_each(|i| mic.push(i as f32).unwrap());
        playback.fill(&mut out, 2);
        assert_eq!(out, [0.0; 20], "not enough yet");

        (21..=30).for_each(|i| mic.push(i as f32).unwrap());
        playback.fill(&mut out, 2);
        assert_eq!((out[0], out[1], out[2], out[19]), (1.0, 1.0, 2.0, 10.0));

        (31..=300).for_each(|i| mic.push(i as f32).unwrap());
        playback.fill(&mut out, 2);
        assert_eq!((out[0], out[19]), (271.0, 280.0), "skipped to the newest");

        playback.fill(&mut [0.0; 40], 2);
        mic.push(1.0).unwrap();
        out = [9.0; 20];
        playback.fill(&mut out, 2);
        assert_eq!(out[0], 1.0, "still playing what's left");
        assert_eq!(out[2], 0.0, "then silent");
        assert!(!playback.playing);
    }
}
