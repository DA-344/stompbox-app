//! What other programs play: which windows there are, what they look like, and their sound.

mod capture;
mod pictures;
mod processes;
mod windows_open;

pub use capture::{Listening, RATE, Target};
pub use pictures::{icon, preview, screen};
pub use windows_open::{Window, find, open};
