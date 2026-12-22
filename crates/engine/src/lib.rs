//! The path a voice takes: microphone, pedals, output. Sounds join it at the end.

mod chain;
mod desk;
mod live;
mod noise;
mod sounds;

pub use chain::{Chain, Controls};
pub use desk::{Level, Switches, Value};
pub use live::{LEVELS_PER_SECOND, Live, Pick, Running, devices, microphones, outputs};
pub use sounds::{How, Player, Sound};
