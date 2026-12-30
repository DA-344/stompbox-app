//! The path a voice takes: microphone, pedals, output. Sounds join it at the end.

mod chain;
mod desk;
mod hidden;
mod live;
mod noise;
mod shared;
mod sounds;

pub use chain::{Chain, Chains, Controls, SOURCES};
pub use desk::{Level, Switches, Value};
pub use live::{LEVELS_PER_SECOND, SHARED_RATE, Live, Pick, Running, devices, microphones, outputs};
pub use shared::Sharer;
pub use sounds::{How, Player, Sound};
