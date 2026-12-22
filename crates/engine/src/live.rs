use std::{
    error::Error,
    mem,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use cpal::{
    BufferSize, Device, ErrorKind, SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use rtrb::{Consumer, Producer, PushError, RingBuffer};

use crate::Chain;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// Windows' id and the name of every microphone.
pub fn microphones() -> Result<Vec<(String, String)>> {
    let all = cpal::default_host().input_devices()?;
    Ok(all.filter_map(|d| Some((d.id().ok()?.id().to_owned(), name(&d)))).collect())
}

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

    /// Plays the microphone through the pedals until the result is dropped. With a monitor, the user hears it as well.
    pub fn start(self, mut chain: Chain, switches: Arc<Switches>, monitor: Option<Pick>) -> Result<Running> {
        let rate = self.sample_rate() as usize;
        let lost = Arc::new(AtomicBool::new(false));
        let failed = || {
            let lost = lost.clone();
            move |e: cpal::Error| {
                // A short gap in the sound, normal while starting. `Playback` recovers from it.
                if e.kind() != ErrorKind::Xrun {
                    eprintln!("Audio problem: {e}");
                    lost.store(true, Relaxed);
                }
            }
        };
        let (output, mut ready) = play_into(&self.out, rate, failed())?;
        let monitor = monitor.map(|wanted| {
            let host = cpal::default_host();
            play_into(&pick(host.output_devices()?, host.default_output_device(), wanted, "output")?, rate, failed())
        });
        let (monitor, mut monitor_ready) = monitor.transpose()?.unzip();

        let (new_chains, mut incoming) = RingBuffer::<Chain>::new(CHAINS);
        let (mut outgoing, old_chains) = RingBuffer::new(CHAINS);
        let (mut measured, levels) = RingBuffer::new(LEVELS_PER_SECOND * 2);

        let mic_channels = self.mic_config.channels as usize;
        let mut mono = Vec::with_capacity(rate);
        let input = self.mic.build_input_stream(
            self.mic_config,
            move |data: &[f32], _: &_| {
                // The old one goes back to be freed elsewhere. Without room for it, the new one waits.
                if !outgoing.is_full()
                    && let Ok(new) = incoming.pop()
                {
                    let _ = outgoing.push(mem::replace(&mut chain, new));
                }
                for part in data.chunks(rate / LEVELS_PER_SECOND * mic_channels) {
                    mono.clear();
                    mono.extend(part.chunks(mic_channels).map(|frame| frame.iter().sum::<f32>() / mic_channels as f32));
                    let before = loudest(&mono);
                    if switches.effects.load(Relaxed) {
                        chain.process(&mut mono);
                    }
                    if switches.muted.load(Relaxed) {
                        mono.fill(0.0);
                    }
                    let _ = measured.push(Level { before, after: loudest(&mono) });
                    // When an output has stopped listening there's no room. Those samples are dropped.
                    for &sample in &mono {
                        let _ = ready.push(sample);
                        if let Some(ready) = &mut monitor_ready {
                            let _ = ready.push(sample);
                        }
                    }
                }
            },
            failed(),
            None,
        )?;
        for stream in [Some(&input), Some(&output), monitor.as_ref()].into_iter().flatten() {
            stream.play()?;
        }
        Ok(Running { _streams: (input, output, monitor), new_chains, old_chains, levels, lost })
    }
}

/// Starts nothing yet: call `play` on the stream.
fn play_into(out: &Device, rate: usize, failed: impl FnMut(cpal::Error) + Send + 'static) -> Result<(Stream, Producer<f32>)> {
    let (ready, waiting) = RingBuffer::new(rate / 2);
    let mut playback = Playback::new(waiting, rate / 50);
    let channels = out.default_output_config()?.channels();
    // The microphone's rate: Windows converts it to the output's.
    let config = StreamConfig { channels, sample_rate: rate as u32, buffer_size: BufferSize::Default };
    let play = move |data: &mut [f32], _: &_| playback.fill(data, channels as usize);
    Ok((out.build_output_stream(config, play, failed, None)?, ready))
}

fn loudest(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, sample| most.max(sample.abs()))
}

/// How many times a second the voice is measured.
pub const LEVELS_PER_SECOND: usize = 200;
/// How many changes of pedals can be waiting.
const CHAINS: usize = 4;

/// How loud the voice was for a moment, from 0 to 1, before and after the pedals.
#[derive(Clone, Copy)]
pub struct Level {
    pub before: f32,
    pub after: f32,
}

/// Can be changed from anywhere while it plays.
pub struct Switches {
    pub effects: AtomicBool,
    pub muted: AtomicBool,
}

impl Default for Switches {
    fn default() -> Self {
        Self { effects: true.into(), muted: false.into() }
    }
}

/// A voice on its way. Stops when dropped.
pub struct Running {
    _streams: (Stream, Stream, Option<Stream>),
    new_chains: Producer<Chain>,
    old_chains: Consumer<Chain>,
    levels: Consumer<Level>,
    lost: Arc<AtomicBool>,
}

impl Running {
    /// Changes the pedals without a gap in the sound. Gives them back if the last changes haven't been picked up yet.
    pub fn replace(&mut self, chain: Chain) -> std::result::Result<(), Chain> {
        while self.old_chains.pop().is_ok() {}
        self.new_chains.push(chain).map_err(|PushError::Full(chain)| chain)
    }

    /// Everything measured since the last call. Keeps about two seconds.
    pub fn levels(&mut self) -> impl Iterator<Item = Level> {
        std::iter::from_fn(|| self.levels.pop().ok())
    }

    /// True once a device stopped working, for example because it was unplugged. Start again then.
    pub fn lost(&self) -> bool {
        self.lost.load(Relaxed)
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
