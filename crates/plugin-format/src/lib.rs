//! What a plugin is: its `plugin.json`, and how plugins depend on each other.

pub mod catalog;
pub mod manifest;

pub use catalog::Catalog;
pub use manifest::Manifest;
