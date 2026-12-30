//! An output that screen recordings and shared screens leave out.
//!
//! Those copy what every program plays, on any output, so also the voice on its way to the Stompbox microphone.
//! Windows can leave a stream out of that, but cpal has no way to ask for it.

use std::{
    slice,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::channel,
    },
    thread::{self, JoinHandle},
};

use windows::{
    Win32::{
        Foundation::{E_FAIL, HANDLE},
        Media::Audio::{
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator,
            WAVEFORMATEX,
        },
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
            Threading::{AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject},
        },
    },
    core::{HSTRING, Owned, Result, w},
};

pub const CHANNELS: usize = 2;
/// Missing from Microsoft's documentation and the bindings. The test in `cable/tests` checks that it works.
const PREVENT_LOOPBACK_CAPTURE: u32 = 0x0100_0000;
/// Bits of a float, which has no name in the bindings we use.
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// In milliseconds. How long it takes at most to notice that it should stop, or that the output is gone.
const PATIENCE: u32 = 200;

/// Plays until it's dropped.
pub struct Hidden {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Hidden {
    /// `fill` gets called live on audio, with [`CHANNELS`] channels. `failed` once, if the output stops working.
    pub fn play(id: &str, rate: u32, mut fill: impl FnMut(&mut [f32]) + Send + 'static, failed: impl FnOnce(String) + Send + 'static) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tell, told) = channel();
        let id = HSTRING::from(id);
        let thread = {
            let stop = stop.clone();
            thread::spawn(move || unsafe {
                let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                match Output::open(&id, rate) {
                    Ok(output) => {
                        let _ = tell.send(Ok(()));
                        let mut task = 0;
                        let priority = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task);
                        if let Err(problem) = output.run(&stop, &mut fill) {
                            failed(problem.to_string());
                        }
                        if let Ok(priority) = priority {
                            let _ = AvRevertMmThreadCharacteristics(priority);
                        }
                    }
                    Err(problem) => _ = tell.send(Err(problem)),
                }
                if com {
                    CoUninitialize();
                }
            })
        };
        let hidden = Self { stop, thread: Some(thread) };
        told.recv().unwrap_or_else(|_| Err(E_FAIL.into()))?;
        Ok(hidden)
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Output {
    client: IAudioClient,
    render: IAudioRenderClient,
    /// Windows sets it when there's room for more.
    room: Owned<HANDLE>,
    size: u32,
}

impl Output {
    unsafe fn open(id: &HSTRING, rate: u32) -> Result<Self> {
        unsafe {
            // The voice matters more than hiding it, in case a version of Windows doesn't know how.
            let client = Self::client(id, rate, PREVENT_LOOPBACK_CAPTURE).or_else(|problem| {
                eprintln!("Screen recordings will hear the voice: {problem}");
                Self::client(id, rate, 0)
            })?;
            let room = Owned::new(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(*room)?;
            Ok(Self { render: client.GetService()?, size: client.GetBufferSize()?, client, room })
        }
    }

    unsafe fn client(id: &HSTRING, rate: u32, flags: u32) -> Result<IAudioClient> {
        let block = (CHANNELS * size_of::<f32>()) as u16;
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * u32::from(block),
            nBlockAlign: block,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // Windows converts it to what the output wants.
        let flags = flags | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient = all.GetDevice(id)?.Activate(CLSCTX_ALL, None)?;
            // With 0, Windows chooses the shortest delay that works.
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &format, None)?;
            Ok(client)
        }
    }

    unsafe fn run(&self, stop: &AtomicBool, fill: &mut impl FnMut(&mut [f32])) -> Result<()> {
        unsafe {
            self.fill(fill)?;
            self.client.Start()?;
            while !stop.load(Relaxed) {
                WaitForSingleObject(*self.room, PATIENCE);
                // Also when nothing came, because this is what tells that the output is gone.
                self.fill(fill)?;
            }
            self.client.Stop()
        }
    }

    unsafe fn fill(&self, fill: &mut impl FnMut(&mut [f32])) -> Result<()> {
        unsafe {
            let frames = self.size - self.client.GetCurrentPadding()?;
            if frames > 0 {
                let data = self.render.GetBuffer(frames)?;
                fill(slice::from_raw_parts_mut(data.cast(), frames as usize * CHANNELS));
                self.render.ReleaseBuffer(frames, 0)?;
            }
            Ok(())
        }
    }
}
