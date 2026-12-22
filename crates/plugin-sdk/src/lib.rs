//! What plugin authors build with.

#[doc(hidden)]
pub mod testing;
pub mod voice;

/// A voice effect. The app makes one per pedal and feeds it the microphone, a small block at a time.
pub trait Effect {
    fn new(sample_rate: f32) -> Self;

    /// Changes `samples` in place. They are mono, from -1.0 to 1.0.
    /// `knobs` has the current values, in the order of `controls` in `plugin.json`.
    ///
    /// This runs on the live audio path: don't allocate, lock or wait here.
    fn process(&mut self, samples: &mut [f32], knobs: &[f32]);
}

/// The most samples the app passes at once.
pub const MAX_BLOCK: usize = 256;
/// The most knobs a pedal can have.
pub const MAX_KNOBS: usize = 4;

/// One running effect, and the memory the app shares with it. Used by [`export_effect`].
#[doc(hidden)]
#[repr(C)]
pub struct Instance<E> {
    pub samples: [f32; MAX_BLOCK],
    pub knobs: [f32; MAX_KNOBS],
    pub effect: E,
}

/// Makes an effect loadable by the app. Call it once, as `plugin_sdk::export_effect!(MyEffect);`.
#[macro_export]
macro_rules! export_effect {
    ($effect:ty) => {
        #[cfg(target_arch = "wasm32")]
        mod stompbox_exports {
            use super::*;
            type Instance = $crate::Instance<$effect>;

            /// Returns the address of the samples, which the knobs come right after.
            #[unsafe(no_mangle)]
            extern "C" fn stompbox_new(sample_rate: f32) -> *mut Instance {
                Box::into_raw(Box::new(Instance {
                    samples: [0.0; $crate::MAX_BLOCK],
                    knobs: [0.0; $crate::MAX_KNOBS],
                    effect: $crate::Effect::new(sample_rate),
                }))
            }

            /// # Safety
            /// `instance` comes from `stompbox_new`, and the app only makes one call at a time.
            #[unsafe(no_mangle)]
            unsafe extern "C" fn stompbox_process(instance: *mut Instance, samples: usize, knobs: usize) {
                let it = unsafe { &mut *instance };
                $crate::Effect::process(&mut it.effect, &mut it.samples[..samples], &it.knobs[..knobs]);
            }
        }
    };
}
