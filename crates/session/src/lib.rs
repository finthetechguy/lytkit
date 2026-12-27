//! An open layout archive with edits and undo, for editors.
//!
//! Everything goes in and out as bytes, so the crate works the same on a desktop and in a browser.

#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod change;
mod error;
mod history;
mod ops;
mod session;

pub use change::Change;
pub use error::Error;
pub use ops::NewPane;
pub use session::{FileKind, Session};
