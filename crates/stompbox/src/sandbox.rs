use std::{fs, path::Path, process::Command};

use crate::Result;

const TARGET: &str = "wasm32-unknown-unknown";

/// Builds a plugin from this repo for the sandbox. Installed plugins will come already built.
pub fn build(id: &str) -> Result<Vec<u8>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let done = Command::new("cargo")
        .args(["build", "--quiet", "--release", "--target", TARGET, "--package", &format!("plugin-{id}")])
        .current_dir(&root)
        .status()?;
    if !done.success() {
        return Err(format!("{id} doesn't build. If the target is missing, run: rustup target add {TARGET}").into());
    }
    let file = root.join(format!("target/{TARGET}/release/plugin_{}.wasm", id.replace('-', "_")));
    fs::read(file).map_err(|_| format!("{id} has no code yet").into())
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use engine::{Chain, Controls};
    use plugin_host::Host;
    use plugin_sdk::Effect;

    use super::*;

    #[test]
    fn robot_sounds_the_same_in_the_sandbox_and_keeps_up() {
        // Ten seconds of a voice-like tone.
        let voice: Vec<f32> = (0..480_000).map(|i| (i as f32 * 0.02).sin() * 0.6).collect();
        let knobs = [90.0, 80.0];
        let mut expected = voice.clone();
        plugin_robot::Robot::new(48_000.0).process(&mut expected, &knobs);

        let mut chain = Chain::default();
        let controls = Controls::new(&knobs);
        chain.add(Host::new().unwrap().load(&build("robot").unwrap(), 48_000.0).unwrap(), controls.clone());
        let mut heard = voice.clone();
        let start = Instant::now();
        heard.chunks_mut(480).for_each(|block| chain.process(block));
        let took = start.elapsed();

        assert!(!controls.broken());
        assert_ne!(heard, voice);
        let furthest = heard.iter().zip(&expected).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(furthest < 1e-3, "off by {furthest}");
        println!("10 s of audio took {took:?}");
        assert!(took.as_secs_f32() < 1.0, "too slow for live audio: {took:?}");

        controls.set_on(false);
        heard.copy_from_slice(&voice);
        chain.process(&mut heard);
        assert_eq!(heard, voice, "switched off, it changes nothing");
    }
}
