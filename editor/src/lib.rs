//! Editor for 3DS and Wii U layouts, on a desktop and in a browser.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod app;
mod canvas;
mod document;
mod drag;
mod fields;
pub mod host;
mod material;
mod player;
mod problems;
mod properties;
mod sample;
mod settings;
mod textures;
mod tree;
mod worker;

pub use app::Editor;
pub use document::Document;
pub use player::Player;
pub use sample::sample;
