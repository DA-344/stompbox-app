use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

use plugin_host::Pedal;
use plugin_sdk::MAX_KNOBS;

/// A pedal's knobs and footswitch. Can be changed from anywhere while it plays.
pub struct Controls {
    knobs: [AtomicU32; MAX_KNOBS],
    count: usize,
    on: AtomicBool,
    broken: AtomicBool,
}

impl Controls {
    pub fn new(knobs: &[f32]) -> Arc<Self> {
        let value = |i: usize| AtomicU32::new(knobs.get(i).copied().unwrap_or(0.0_f32).to_bits());
        Arc::new(Self {
            knobs: std::array::from_fn(value),
            count: knobs.len().min(MAX_KNOBS),
            on: AtomicBool::new(true),
            broken: AtomicBool::new(false),
        })
    }

    pub fn set_knob(&self, index: usize, value: f32) {
        self.knobs[index].store(value.to_bits(), Relaxed);
    }

    pub fn set_on(&self, on: bool) {
        self.on.store(on, Relaxed);
    }

    /// True once the plugin has crashed. The voice then goes past it unchanged.
    pub fn broken(&self) -> bool {
        self.broken.load(Relaxed)
    }
}

/// Where sound comes from: the microphone, the user's sounds, and other programs.
pub const SOURCES: usize = 3;
/// The pedals of each source.
pub type Chains = [Chain; SOURCES];

/// Pedals in the order the voice goes through them.
#[derive(Default)]
pub struct Chain(Vec<(Pedal, Arc<Controls>)>);

impl Chain {
    pub fn add(&mut self, pedal: Pedal, controls: Arc<Controls>) {
        self.0.push((pedal, controls));
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        for (pedal, controls) in &mut self.0 {
            if !controls.on.load(Relaxed) || controls.broken() {
                continue;
            }
            let knobs: [f32; MAX_KNOBS] = std::array::from_fn(|i| f32::from_bits(controls.knobs[i].load(Relaxed)));
            if pedal.process(samples, &knobs[..controls.count]).is_err() {
                controls.broken.store(true, Relaxed);
            }
            // Whatever a plugin does, the next one and your ears get a normal signal.
            for sample in &mut *samples {
                *sample = if sample.is_finite() { sample.clamp(-1.0, 1.0) } else { 0.0 };
            }
        }
    }
}
