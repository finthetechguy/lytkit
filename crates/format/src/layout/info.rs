//! The `lyt1` section: how the layout is placed on the screen and its size.

use alloc::vec::Vec;

use crate::error::Result;
use crate::reader::Reader;
use crate::writer::Writer;

/// The `lyt1` section.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutInfo {
    /// Origin of the layout: 0 puts it at the top left of the screen, 1 at the center.
    pub origin: u8,
    /// Bytes after the origin, normally zero.
    pub reserved: [u8; 3],
    /// Screen width.
    pub width: f32,
    /// Screen height.
    pub height: f32,
    /// Bytes after the known fields, from newer versions.
    pub extra: Vec<u8>,
}

impl LayoutInfo {
    /// The section magic.
    pub const MAGIC: [u8; 4] = *b"lyt1";

    /// True if the layout origin is the center of the screen.
    pub fn draws_from_center(&self) -> bool {
        self.origin & 1 != 0
    }

    /// Reads the section body.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(LayoutInfo {
            origin: r.u8()?,
            reserved: r.array()?,
            width: r.f32()?,
            height: r.f32()?,
            extra: r.rest().to_vec(),
        })
    }

    /// Writes the section body.
    pub fn write(&self, w: &mut Writer) -> Result<()> {
        w.u8(self.origin);
        w.bytes(&self.reserved);
        w.f32(self.width);
        w.f32(self.height);
        w.bytes(&self.extra);
        Ok(())
    }
}
