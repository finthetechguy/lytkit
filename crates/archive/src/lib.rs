//! Read and write darc archives and LZ11 data.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod lz11;

pub use lytkit_format::{Context, Endian, Error, ErrorKind, Reader, Result, Writer};
