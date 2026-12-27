//! Editor for 3DS and Wii U layouts, on a desktop and in a browser.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod app;
mod canvas;
mod document;
mod drag;
mod fields;
pub mod host;
mod properties;
mod tree;
mod worker;

pub use app::Editor;
pub use document::Document;
