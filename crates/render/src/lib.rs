//! Deterministic CPU renderer for layouts.
//!
//! Every step uses a fixed order of float operations and integer colour maths, so a render gives the
//! same pixels on every target.

#![deny(missing_docs)]
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod blend;
pub mod raster;
pub mod target;
pub mod tev;
pub mod texture;

pub use blend::BlendState;
pub use raster::{Fragment, Gradient, Shader, Vertex, draw_quad, draw_triangle};
pub use target::{Screen, Target};
pub use tev::TevProgram;
pub use texture::{Sampler, TextureImage};

#[cfg(test)]
pub(crate) mod test_util {
    /// FNV-1a over `bytes`, to pin render output in tests.
    pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
            (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }
}
