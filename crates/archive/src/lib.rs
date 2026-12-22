//! Read and write darc archives and LZ11 data.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod darc;
pub mod lz11;

pub use darc::{Compression, Darc, Dir, File, Node};

pub use lytkit_format::{Context, Endian, Error, ErrorKind, Reader, Result, Writer};
