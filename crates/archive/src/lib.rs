//! Read and write darc and SARC archives with BLZ, LZ10, LZ11 and Yaz0 compression.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod blz;
pub mod darc;
mod lz;
pub mod lz10;
pub mod lz11;
pub mod sarc;
pub mod yaz0;
pub use sarc::Sarc;

pub use darc::{Compression, Darc, Dir, File, Node};

pub use lytkit_format::{Context, Endian, Error, ErrorKind, Reader, Result, Writer};

/// Reads files from a plain darc or SARC for lookup by path.
pub fn read_files(data: &[u8]) -> Result<Darc> {
    if data.starts_with(b"SARC") {
        Ok(Sarc::read(data)?.into_files())
    } else {
        Darc::read(data)
    }
}
