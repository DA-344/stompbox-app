//! The path a voice takes: microphone, pedals, output. Sounds join it at the end.

mod chain;
mod live;
mod sounds;

pub use chain::{Chain, Controls};
pub use live::{LEVELS_PER_SECOND, Level, Live, Pick, Running, Switches, devices, microphones};
pub use sounds::{Player, Sound};
