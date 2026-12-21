//! What plugin authors build with.

/// A voice effect. The app makes one per pedal and feeds it the microphone, a small block at a time.
pub trait Effect {
    fn new(sample_rate: f32) -> Self;

    /// Changes `samples` in place. They are mono, from -1.0 to 1.0.
    /// `knobs` has the current values, in the order of `controls` in `plugin.json`.
    ///
    /// This runs on the live audio path: don't allocate, lock or wait here.
    fn process(&mut self, samples: &mut [f32], knobs: &[f32]);
}
