//! Read and write darc archives, and BLZ, LZ10 and LZ11 data.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod blz;
pub mod darc;
mod lz;
pub mod lz10;
pub mod lz11;

pub use darc::{Compression, Darc, Dir, File, Node};

pub use lytkit_format::{Context, Endian, Error, ErrorKind, Reader, Result, Writer};
