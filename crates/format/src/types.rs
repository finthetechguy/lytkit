//! Small value types shared by sections.

use crate::error::Result;
use crate::reader::Reader;
use crate::writer::Writer;

/// An 8-bit RGBA colour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Rgba {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Alpha.
    pub a: u8,
}

impl Rgba {
    /// Opaque white.
    pub const WHITE: Rgba = Rgba::new(255, 255, 255, 255);
    /// Transparent black.
    pub const TRANSPARENT: Rgba = Rgba::new(0, 0, 0, 0);

    /// Creates a colour.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Rgba { r, g, b, a }
    }

    /// The channels in R, G, B, A order.
    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }

    /// Reads four bytes in R, G, B, A order.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        let [r_, g, b, a] = r.array()?;
        Ok(Rgba::new(r_, g, b, a))
    }

    /// Writes four bytes in R, G, B, A order.
    pub fn write(&self, w: &mut Writer) {
        w.bytes(&self.to_array());
    }
}

/// A pair of floats.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec2 {
    /// X, or S for texture coordinates.
    pub x: f32,
    /// Y, or T for texture coordinates.
    pub y: f32,
}

impl Vec2 {
    /// Creates a vector.
    pub const fn new(x: f32, y: f32) -> Self {
        Vec2 { x, y }
    }

    /// Reads two floats.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Vec2::new(r.f32()?, r.f32()?))
    }

    /// Writes two floats.
    pub fn write(&self, w: &mut Writer) {
        w.f32(self.x);
        w.f32(self.y);
    }
}

/// Three floats.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vec3 {
    /// X.
    pub x: f32,
    /// Y.
    pub y: f32,
    /// Z.
    pub z: f32,
}

impl Vec3 {
    /// Creates a vector.
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Vec3 { x, y, z }
    }

    /// Reads three floats.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(Vec3::new(r.f32()?, r.f32()?, r.f32()?))
    }

    /// Writes three floats.
    pub fn write(&self, w: &mut Writer) {
        w.f32(self.x);
        w.f32(self.y);
        w.f32(self.z);
    }
}

/// Texture coordinates for the four corners of a quad.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TexCoords {
    /// Top left.
    pub top_left: Vec2,
    /// Top right.
    pub top_right: Vec2,
    /// Bottom left.
    pub bottom_left: Vec2,
    /// Bottom right.
    pub bottom_right: Vec2,
}

impl TexCoords {
    /// Size of one set in a file.
    pub const SIZE: usize = 32;

    /// Reads one set.
    pub fn read(r: &mut Reader<'_>) -> Result<Self> {
        Ok(TexCoords {
            top_left: Vec2::read(r)?,
            top_right: Vec2::read(r)?,
            bottom_left: Vec2::read(r)?,
            bottom_right: Vec2::read(r)?,
        })
    }

    /// Writes one set.
    pub fn write(&self, w: &mut Writer) {
        for v in [
            self.top_left,
            self.top_right,
            self.bottom_left,
            self.bottom_right,
        ] {
            v.write(w);
        }
    }
}

/// Colours for the four corners of a quad, in top left, top right, bottom left, bottom right order.
pub type VertexColors = [Rgba; 4];

/// Reads four corner colours.
pub fn read_vertex_colors(r: &mut Reader<'_>) -> Result<VertexColors> {
    Ok([
        Rgba::read(r)?,
        Rgba::read(r)?,
        Rgba::read(r)?,
        Rgba::read(r)?,
    ])
}

/// Writes four corner colours.
pub fn write_vertex_colors(w: &mut Writer, colors: &VertexColors) {
    for c in colors {
        c.write(w);
    }
}
