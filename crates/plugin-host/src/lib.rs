//! Runs plugin code in a sandbox: it can only touch its own memory, and gets stopped if it hangs.

use std::{collections::HashMap, fmt, sync::Mutex, thread, time::Duration};

use plugin_sdk::{MAX_BLOCK, MAX_KNOBS};
use wasmtime::{Config, Engine, Instance, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc};

const TICK: Duration = Duration::from_millis(5);
/// Far more than an effect ever needs for one block, so only a stuck one hits it.
const MAX_TICKS: u64 = 10;
const MAX_MEMORY: usize = 64 << 20;

#[derive(Debug)]
pub struct Error(String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}

fn because(what: &str, error: impl fmt::Display) -> Error {
    Error(format!("{what}: {error}"))
}

/// Compiles plugins. Make one and keep it as long as its plugins run.
pub struct Host {
    engine: Engine,
    /// Compiling takes a while, and people go back and forth between voices.
    compiled: Mutex<HashMap<Vec<u8>, Module>>,
}

impl Host {
    pub fn new() -> Result<Self, Error> {
        let engine = Engine::new(Config::new().epoch_interruption(true)).map_err(|e| because("can't start the sandbox", e))?;
        // The clock that running plugins are timed with. Stops when the last of them is gone.
        let clock = engine.weak();
        thread::spawn(move || {
            while let Some(engine) = clock.upgrade() {
                engine.increment_epoch();
                drop(engine);
                thread::sleep(TICK);
            }
        });
        Ok(Self { engine, compiled: Mutex::default() })
    }

    pub fn load(&self, wasm: &[u8], sample_rate: f32) -> Result<Pedal, Error> {
        let module = self.compile(wasm)?;
        let limits = StoreLimitsBuilder::new().memory_size(MAX_MEMORY).build();
        let mut store = Store::new(&self.engine, limits);
        store.limiter(|limits| limits);
        store.set_epoch_deadline(MAX_TICKS);
        // No imports: an effect gets samples and knobs, and nothing else from the PC.
        let instance = Instance::new(&mut store, &module, &[]).map_err(|e| because("the plugin can't start", e))?;
        let wrong = |e| because("the plugin wasn't made with export_effect!", e);
        let new = instance.get_typed_func::<f32, u32>(&mut store, "stompbox_new").map_err(wrong)?;
        let process = instance.get_typed_func(&mut store, "stompbox_process").map_err(wrong)?;
        let memory = instance.get_memory(&mut store, "memory").ok_or_else(|| Error("the plugin has no memory".into()))?;
        let address = new.call(&mut store, sample_rate).map_err(|e| because("the plugin can't start", e))?;
        Ok(Pedal { store, memory, process, address })
    }

    fn compile(&self, wasm: &[u8]) -> Result<Module, Error> {
        let mut compiled = self.compiled.lock().unwrap();
        if let Some(module) = compiled.get(wasm) {
            return Ok(module.clone());
        }
        let module = Module::new(&self.engine, wasm).map_err(|e| because("this isn't a plugin", e))?;
        // Old versions of plugins that were updated meanwhile.
        if compiled.len() >= 64 {
            compiled.clear();
        }
        compiled.insert(wasm.to_vec(), module.clone());
        Ok(module)
    }
}

/// One running effect.
pub struct Pedal {
    store: Store<StoreLimits>,
    memory: Memory,
    process: TypedFunc<(u32, u32, u32), ()>,
    /// Where its samples are, followed by its knobs.
    address: u32,
}

impl Pedal {
    /// Changes `samples` in place. If it fails, the block it failed on is left as it was, and the pedal
    /// shouldn't be used again.
    pub fn process(&mut self, samples: &mut [f32], knobs: &[f32]) -> Result<(), Error> {
        samples.chunks_mut(MAX_BLOCK).try_for_each(|block| self.block(block, &knobs[..knobs.len().min(MAX_KNOBS)]))
    }

    fn block(&mut self, samples: &mut [f32], knobs: &[f32]) -> Result<(), Error> {
        let at = self.address as usize;
        let (sample_bytes, knob_bytes) = (samples.len() * 4, knobs.len() * 4);
        // Checked, because the address comes from the plugin.
        let outside = || Error("the plugin gave an address outside its memory".into());

        let shared = self.memory.data_mut(&mut self.store).get_mut(at..).ok_or_else(outside)?;
        write(shared.get_mut(..sample_bytes).ok_or_else(outside)?, samples);
        write(shared.get_mut(MAX_BLOCK * 4..).and_then(|s| s.get_mut(..knob_bytes)).ok_or_else(outside)?, knobs);

        self.store.set_epoch_deadline(MAX_TICKS);
        self.process
            .call(&mut self.store, (self.address, samples.len() as u32, knobs.len() as u32))
            .map_err(|e| because("the plugin crashed or got stuck", e.root_cause()))?;

        let result = self.memory.data(&self.store).get(at..at + sample_bytes).ok_or_else(outside)?;
        for (sample, bytes) in samples.iter_mut().zip(result.as_chunks().0) {
            *sample = f32::from_le_bytes(*bytes);
        }
        Ok(())
    }
}

fn write(memory: &mut [u8], values: &[f32]) {
    for (bytes, value) in memory.as_chunks_mut().0.iter_mut().zip(values) {
        *bytes = value.to_le_bytes();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(process: &str, address: u32) -> Result<Pedal, Error> {
        let wasm = wat::parse_str(format!(
            r#"(module (memory (export "memory") 1)
                (func (export "stompbox_new") (param f32) (result i32) (i32.const {address}))
                (func (export "stompbox_process") (param i32 i32 i32) {process}))"#
        ));
        Host::new()?.load(&wasm.unwrap(), 48_000.0)
    }

    #[test]
    fn a_stuck_plugin_is_stopped_and_the_voice_kept() {
        let mut samples = [0.5; 100];
        let mut pedal = load("(loop (br 0))", 0).unwrap();
        assert!(pedal.process(&mut samples, &[]).is_err());
        assert_eq!(samples, [0.5; 100]);
    }

    #[test]
    fn knobs_reach_the_plugin() {
        // Writes the second knob over the first sample.
        let mut pedal = load("(f32.store (local.get 0) (f32.load offset=1028 (local.get 0)))", 64).unwrap();
        let mut samples = [0.5; 2];
        pedal.process(&mut samples, &[1.0, 0.25]).unwrap();
        assert_eq!(samples, [0.25, 0.5]);
    }

    #[test]
    fn bad_plugins_are_refused() {
        for address in [65_536, 65_000, u32::MAX] {
            assert!(load("", address).unwrap().process(&mut [0.0; 256], &[1.0]).is_err());
        }
        let host = Host::new().unwrap();
        assert!(host.load(b"hello", 48_000.0).is_err());
        let wants_more = wat::parse_str(r#"(module (import "pc" "delete_files" (func)))"#).unwrap();
        assert!(host.load(&wants_more, 48_000.0).is_err());
    }
}
