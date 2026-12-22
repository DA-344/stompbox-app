//! Copies the sound of a program and everything it started, before it's mixed with the others'. The user still hears it.

use std::{
    collections::HashSet,
    mem::{ManuallyDrop, size_of},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use rtrb::{Consumer, Producer, RingBuffer};
use windows::Win32::{
    Foundation::E_FAIL,
    Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
        AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
        AudioSessionStateActive, DEVICE_STATE_ACTIVE, IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
        IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient, IAudioSessionControl2, IAudioSessionManager2,
        IMMDeviceEnumerator, MMDeviceEnumerator, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        WAVEFORMATEX, eRender,
    },
    System::{
        Com::{
            BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
            StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0},
        },
        Variant::VT_BLOB,
    },
};
use windows_core::{IUnknown, Interface, Ref, Result, implement};

use crate::processes::Processes;

/// How many samples a second there are, whatever the program plays.
pub const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// Bits of a float, which has no name in the bindings we use.
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// Packets come every 10 ms.
const LOOK_EVERY: Duration = Duration::from_millis(4);
const FIND_EVERY: Duration = Duration::from_millis(1000);

/// In a call, the others would hear themselves, so these are never listened to.
pub const CALLS: [&str; 16] = [
    "discord.exe", "discordptb.exe", "discordcanary.exe", "discorddevelopment.exe", "vesktop.exe", "legcord.exe", "ts3client_win64.exe",
    "ts3client_win32.exe", "teamspeak.exe", "mumble.exe", "skype.exe", "ms-teams.exe", "teams.exe", "zoom.exe", "guilded.exe", "whatsapp.exe",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A program, with all of its windows.
    Program(u32),
    /// All of them, except this one and calls.
    Everything,
}

/// Goes on until it's dropped.
pub struct Listening {
    stop: Arc<AtomicBool>,
    over: Arc<AtomicBool>,
    taps: Receiver<Consumer<f32>>,
    thread: Option<JoinHandle<()>>,
}

impl Listening {
    /// Waits until it's known whether it works.
    pub fn start(target: Target) -> Result<Self> {
        let (stop, over) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (new, taps) = channel();
        let (tell, told) = channel();
        let thread = {
            let (stop, over) = (stop.clone(), over.clone());
            thread::spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    listen(target, &stop, &new, &tell);
                    CoUninitialize();
                }
                over.store(true, Relaxed);
            })
        };
        let listening = Self { stop, over, taps, thread: Some(thread) };
        told.recv().unwrap_or_else(|_| Err(E_FAIL.into()))?;
        Ok(listening)
    }

    /// Where new sound comes out, mono. There's one for each program. After dropping one, a new one follows.
    pub fn taps(&self) -> impl Iterator<Item = Consumer<f32>> {
        self.taps.try_iter()
    }

    /// True once the program has closed.
    pub fn over(&self) -> bool {
        self.over.load(Relaxed)
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(target: Target, stop: &AtomicBool, new: &Sender<Consumer<f32>>, tell: &Sender<Result<()>>) {
    let mut sources = Vec::new();
    if let Target::Program(process) = target {
        match Source::open(process) {
            Ok(source) => sources.push(source),
            Err(problem) => return drop(tell.send(Err(problem))),
        }
    }
    let _ = tell.send(Ok(()));
    let mut look = Instant::now();
    // Those that can't be opened aren't tried again and again.
    let mut refused = HashSet::new();
    while !stop.load(Relaxed) {
        if Instant::now() >= look {
            look = Instant::now() + FIND_EVERY;
            if let Ok(processes) = Processes::now() {
                sources.retain(|source| processes.running(source.process));
                match target {
                    Target::Program(_) if sources.is_empty() => return,
                    Target::Program(_) => {}
                    Target::Everything => {
                        let playing = playing().unwrap_or_default();
                        for process in wanted(&playing, &processes, std::process::id()) {
                            // One that's already in someone else's tree would be heard twice.
                            let known = processes.line(process).any(|id| sources.iter().any(|s: &Source| s.process == id));
                            if known || refused.contains(&process) {
                                continue;
                            }
                            match Source::open(process) {
                                Ok(source) => {
                                    sources.retain(|other| !processes.line(other.process).any(|id| id == process));
                                    sources.push(source);
                                }
                                Err(_) => _ = refused.insert(process),
                            }
                        }
                    }
                }
            }
        }
        // One that stops working, for example with another output, is found again.
        sources.retain_mut(|source| source.pump(new).is_ok());
        if sources.is_empty() && matches!(target, Target::Program(_)) {
            let Target::Program(process) = target else { return };
            match Source::open(process) {
                Ok(source) => sources.push(source),
                Err(_) => return,
            }
        }
        thread::sleep(LOOK_EVERY);
    }
}

/// Which programs to listen to, out of those that play something.
fn wanted(playing: &[u32], processes: &Processes, own: u32) -> Vec<u32> {
    let fine = |id: &u32| *id != 0 && !processes.line(*id).any(|id| id == own) && !CALLS.contains(&processes.name(*id));
    let all: Vec<_> = playing.iter().copied().filter(fine).collect();
    let mut wanted: Vec<_> = all.iter().copied().filter(|id| !processes.line(*id).skip(1).any(|parent| all.contains(&parent))).collect();
    wanted.sort_unstable();
    wanted.dedup();
    wanted
}

/// Programs that play something, on any output.
fn playing() -> Result<Vec<u32>> {
    let mut found = Vec::new();
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let outputs = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..outputs.GetCount()? {
            let Ok(manager) = outputs.Item(i)?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let sessions = manager.GetSessionEnumerator()?;
            for j in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(j)?.cast()?;
                if session.GetState()? == AudioSessionStateActive {
                    found.push(session.GetProcessId().unwrap_or(0));
                }
            }
        }
    }
    Ok(found)
}

struct Source {
    process: u32,
    client: IAudioClient,
    packets: IAudioCaptureClient,
    out: Option<Producer<f32>>,
}

impl Source {
    fn open(process: u32) -> Result<Self> {
        let client = activate(process)?;
        let block = (CHANNELS * size_of::<f32>()) as u16;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        unsafe {
            let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // 200 ms, in units of 100 ns.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
            let packets = client.GetService()?;
            client.Start()?;
            Ok(Self { process, client, packets, out: None })
        }
    }

    /// Passes on what has been played since the last time.
    fn pump(&mut self, new: &Sender<Consumer<f32>>) -> Result<()> {
        unsafe {
            while self.packets.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.packets.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                if self.out.as_ref().is_none_or(Producer::is_abandoned) {
                    let (out, tap) = RingBuffer::new(RATE as usize);
                    self.out = Some(out);
                    let _ = new.send(tap);
                }
                if let Some(out) = &mut self.out {
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
                    let samples = if silent { &[][..] } else { std::slice::from_raw_parts(data.cast::<f32>(), frames as usize * CHANNELS) };
                    // Without room, nobody is reading. Those are dropped.
                    for i in 0..frames as usize {
                        let sample = samples.get(i * CHANNELS..(i + 1) * CHANNELS).map_or(0.0, |frame| frame.iter().sum::<f32>() / CHANNELS as f32);
                        let _ = out.push(sample);
                    }
                }
                self.packets.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

/// Works since Windows 10 2004.
fn activate(process: u32) -> Result<IAudioClient> {
    let mut wanted = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let blob = BLOB { cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32, pBlobData: (&raw mut wanted).cast() };
    // Not dropped, because that would free `wanted`, which is on the stack.
    let variant = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_BLOB, Anonymous: PROPVARIANT_0_0_0 { blob }, ..Default::default() }),
        },
    });
    let (tell, told) = channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Done(tell).into();
    unsafe {
        let work = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&raw const *variant), &handler)?;
        told.recv_timeout(Duration::from_secs(5)).map_err(|_| E_FAIL)?;
        let (mut result, mut client) = (E_FAIL, None::<IUnknown>);
        work.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        client.ok_or(E_FAIL)?.cast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_ourselves_and_children_are_left_out() {
        let processes = Processes::fake(&[
            (1, 0, "explorer.exe"), (10, 1, "chrome.exe"), (11, 10, "chrome.exe"), (20, 1, "discord.exe"), (21, 20, "discord.exe"),
            (30, 1, "stompbox-desktop.exe"), (31, 30, "msedgewebview2.exe"), (40, 1, "game.exe"),
        ]);
        assert_eq!(wanted(&[0, 11, 21, 31, 30, 40, 40], &processes, 30), [11, 40]);
        assert_eq!(wanted(&[11, 10], &processes, 30), [10], "once, though both play");
    }
}
