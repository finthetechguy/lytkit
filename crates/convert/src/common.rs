//! Shared lossless TOML helpers for headers, names, floats and raw bytes.

use lytkit_format::{Endian, FileHeader, FixedName, RawSection, Rgba, TexCoords, Vec2, Vec3};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::Error;

/// Encodes bytes as lowercase hexadecimal text.
pub(crate) fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

/// Decodes hexadecimal text into bytes.
pub(crate) fn hex_to_bytes(hex: &str) -> Result<Vec<u8>, Error> {
    if !hex.len().is_multiple_of(2) {
        return Err(Error::InvalidToml("hex string has odd length".into()));
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push(hi << 4 | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, Error> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(Error::InvalidToml(format!("invalid hex digit '{b}'"))),
    }
}

/// Lossless hex serialization for `Vec<u8>` fields.
pub(crate) mod hex_bytes {
    use super::*;

    /// Serializes bytes as a lowercase hex string.
    pub(crate) fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&bytes_to_hex(bytes))
    }

    /// Deserializes bytes from a hex string.
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(d)?;
        hex_to_bytes(&text).map_err(serde::de::Error::custom)
    }
}

/// Lossless `u32` serialization as a `0x`-prefixed hex string.
pub(crate) mod hex_u32 {
    use super::*;

    /// Serializes a `u32` as `0x` plus 8 lowercase hex digits.
    pub(crate) fn serialize<S: Serializer>(v: &u32, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&format!("0x{v:08x}"))
    }

    /// Deserializes a `u32` from a hex string (with or without `0x`) or integer.
    pub(crate) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<u32, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Int(u32),
            Str(String),
        }
        match Repr::deserialize(d)? {
            Repr::Int(v) => Ok(v),
            Repr::Str(text) => {
                let stripped = text
                    .strip_prefix("0x")
                    .or_else(|| text.strip_prefix("0X"))
                    .unwrap_or(&text);
                u32::from_str_radix(stripped, 16).map_err(serde::de::Error::custom)
            }
        }
    }
}

/// An `f32` wrapper that preserves exact NaN bit patterns in TOML.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Float32(pub(crate) f32);

impl Serialize for Float32 {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0.is_nan() {
            s.serialize_str(&format!("nan:{:08x}", self.0.to_bits()))
        } else {
            s.serialize_f64(f64::from(self.0))
        }
    }
}

impl<'de> Deserialize<'de> for Float32 {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Float(f64),
            Int(i64),
            Str(String),
        }
        match Repr::deserialize(d)? {
            Repr::Float(v) => Ok(Float32(v as f32)),
            Repr::Int(v) => Ok(Float32(v as f32)),
            Repr::Str(text) => {
                let hex = text
                    .strip_prefix("nan:")
                    .ok_or_else(|| serde::de::Error::custom("expected float or nan:<hex>"))?;
                let bits = u32::from_str_radix(hex, 16).map_err(serde::de::Error::custom)?;
                Ok(Float32(f32::from_bits(bits)))
            }
        }
    }
}

/// A lossless representation of a fixed-size null-padded name field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum NameDoc {
    /// A valid UTF-8 name with only zero bytes after the first zero.
    Text(String),
    /// Exact raw bytes for names with trailing data or non-UTF-8 bytes.
    Raw {
        /// Hex-encoded bytes of the full fixed-size field.
        hex: String,
    },
}

impl NameDoc {
    /// Converts a fixed-size name into its TOML form.
    pub(crate) fn from_fixed<const N: usize>(name: &FixedName<N>) -> Self {
        let len = name.0.iter().position(|&b| b == 0).unwrap_or(N);
        let tail_zero = name.0[len..].iter().all(|&b| b == 0);
        if tail_zero && let Ok(text) = std::str::from_utf8(&name.0[..len]) {
            return NameDoc::Text(text.to_owned());
        }
        NameDoc::Raw {
            hex: bytes_to_hex(&name.0),
        }
    }

    /// Converts back into a fixed-size name.
    pub(crate) fn to_fixed<const N: usize>(&self) -> Result<FixedName<N>, Error> {
        match self {
            NameDoc::Text(text) => FixedName::new(text).ok_or_else(|| {
                Error::InvalidToml(format!("name '{text}' does not fit in {N} bytes"))
            }),
            NameDoc::Raw { hex } => {
                let bytes = hex_to_bytes(hex)?;
                let array: [u8; N] = bytes.try_into().map_err(|_| {
                    Error::InvalidToml(format!("raw name must be exactly {N} bytes"))
                })?;
                Ok(FixedName(array))
            }
        }
    }

    /// Plain text if this name is clean UTF-8 without trailing bytes.
    pub(crate) fn as_text(&self) -> Option<&str> {
        match self {
            NameDoc::Text(s) => Some(s),
            NameDoc::Raw { .. } => None,
        }
    }
}

/// Keeps the first `M` bytes of a name.
pub(crate) fn cut_name<const N: usize, const M: usize>(name: &FixedName<N>) -> FixedName<M> {
    let mut out = FixedName([0; M]);
    let len = N.min(M);
    out.0[..len].copy_from_slice(&name.0[..len]);
    out
}

/// Lossless representation of a 4-byte section or file magic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum MagicDoc {
    /// Printable ASCII magic.
    Text(String),
    /// Exact raw bytes for non-ASCII magics.
    Raw {
        /// Hex-encoded 4-byte magic.
        hex: String,
    },
}

impl MagicDoc {
    /// Converts a 4-byte magic into its TOML form.
    pub(crate) fn from_bytes(magic: [u8; 4]) -> Self {
        if magic.iter().all(|b| b.is_ascii_graphic()) {
            let s = String::from_utf8(magic.to_vec()).unwrap_or_default();
            MagicDoc::Text(s)
        } else {
            MagicDoc::Raw {
                hex: bytes_to_hex(&magic),
            }
        }
    }

    /// Converts back into a 4-byte magic.
    pub(crate) fn to_bytes(&self) -> Result<[u8; 4], Error> {
        match self {
            MagicDoc::Text(s) => s
                .as_bytes()
                .try_into()
                .map_err(|_| Error::InvalidToml(format!("magic '{s}' must be 4 bytes"))),
            MagicDoc::Raw { hex } => {
                let bytes = hex_to_bytes(hex)?;
                bytes
                    .try_into()
                    .map_err(|_| Error::InvalidToml("raw magic must be 4 bytes".into()))
            }
        }
    }
}

/// Byte order of a binary file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum EndianDoc {
    /// Little-endian.
    Little,
    /// Big-endian.
    Big,
}

impl From<Endian> for EndianDoc {
    fn from(e: Endian) -> Self {
        match e {
            Endian::Little => EndianDoc::Little,
            Endian::Big => EndianDoc::Big,
        }
    }
}

impl From<EndianDoc> for Endian {
    fn from(e: EndianDoc) -> Self {
        match e {
            EndianDoc::Little => Endian::Little,
            EndianDoc::Big => Endian::Big,
        }
    }
}

/// TOML form of [`FileHeader`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HeaderDoc {
    /// File magic.
    pub(crate) magic: MagicDoc,
    /// Byte order.
    pub(crate) endian: EndianDoc,
    /// Version word as hex.
    #[serde(with = "hex_u32")]
    pub(crate) version: u32,
    /// Reserved field after the section count.
    #[serde(default, skip_serializing_if = "is_zero_u16")]
    pub(crate) reserved: u16,
    /// Extra header bytes past `0x14`.
    #[serde(default, with = "hex_bytes", skip_serializing_if = "Vec::is_empty")]
    pub(crate) extra: Vec<u8>,
}

impl HeaderDoc {
    /// Converts from a binary file header.
    pub(crate) fn from_header(h: &FileHeader) -> Self {
        HeaderDoc {
            magic: MagicDoc::from_bytes(h.magic),
            endian: h.endian.into(),
            version: h.version,
            reserved: h.reserved,
            extra: h.extra.clone(),
        }
    }

    /// True for a Wii U file.
    pub(crate) fn is_cafe(&self) -> bool {
        matches!(&self.magic, MagicDoc::Text(m) if m.starts_with('F'))
            && self.endian == EndianDoc::Big
    }

    /// Converts back into a binary file header.
    pub(crate) fn to_header(&self) -> Result<FileHeader, Error> {
        Ok(FileHeader {
            magic: self.magic.to_bytes()?,
            endian: self.endian.into(),
            version: self.version,
            reserved: self.reserved,
            extra: self.extra.clone(),
        })
    }
}

/// TOML form of [`RawSection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RawSectionDoc {
    /// Section magic.
    pub(crate) magic: MagicDoc,
    /// Section body as lowercase hex.
    #[serde(with = "hex_bytes")]
    pub(crate) body: Vec<u8>,
}

impl RawSectionDoc {
    /// Converts from a raw section.
    pub(crate) fn from_raw(s: &RawSection) -> Self {
        RawSectionDoc {
            magic: MagicDoc::from_bytes(s.magic),
            body: s.body.clone(),
        }
    }

    /// Converts back into a raw section.
    pub(crate) fn to_raw(&self) -> Result<RawSection, Error> {
        Ok(RawSection {
            magic: self.magic.to_bytes()?,
            body: self.body.clone(),
        })
    }
}

/// TOML form of [`TexCoords`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct TexCoordsDoc {
    /// Top left coordinate.
    pub(crate) top_left: [Float32; 2],
    /// Top right coordinate.
    pub(crate) top_right: [Float32; 2],
    /// Bottom left coordinate.
    pub(crate) bottom_left: [Float32; 2],
    /// Bottom right coordinate.
    pub(crate) bottom_right: [Float32; 2],
}

impl From<TexCoords> for TexCoordsDoc {
    fn from(t: TexCoords) -> Self {
        TexCoordsDoc {
            top_left: vec2_to_arr(t.top_left),
            top_right: vec2_to_arr(t.top_right),
            bottom_left: vec2_to_arr(t.bottom_left),
            bottom_right: vec2_to_arr(t.bottom_right),
        }
    }
}

impl From<TexCoordsDoc> for TexCoords {
    fn from(t: TexCoordsDoc) -> Self {
        TexCoords {
            top_left: arr_to_vec2(t.top_left),
            top_right: arr_to_vec2(t.top_right),
            bottom_left: arr_to_vec2(t.bottom_left),
            bottom_right: arr_to_vec2(t.bottom_right),
        }
    }
}

/// Converts [`Rgba`] to `[r, g, b, a]`.
pub(crate) fn rgba_to_arr(c: Rgba) -> [u8; 4] {
    c.to_array()
}

/// Converts `[r, g, b, a]` to [`Rgba`].
pub(crate) fn arr_to_rgba(a: [u8; 4]) -> Rgba {
    Rgba::new(a[0], a[1], a[2], a[3])
}

/// Converts [`Vec2`] to `[Float32; 2]`.
pub(crate) fn vec2_to_arr(v: Vec2) -> [Float32; 2] {
    [Float32(v.x), Float32(v.y)]
}

/// Converts `[Float32; 2]` to [`Vec2`].
pub(crate) fn arr_to_vec2(a: [Float32; 2]) -> Vec2 {
    Vec2::new(a[0].0, a[1].0)
}

/// Converts [`Vec3`] to `[Float32; 3]`.
pub(crate) fn vec3_to_arr(v: Vec3) -> [Float32; 3] {
    [Float32(v.x), Float32(v.y), Float32(v.z)]
}

/// Converts `[Float32; 3]` to [`Vec3`].
pub(crate) fn arr_to_vec3(a: [Float32; 3]) -> Vec3 {
    Vec3::new(a[0].0, a[1].0, a[2].0)
}

/// True when `v` is zero.
pub(crate) fn is_zero_u8(v: &u8) -> bool {
    *v == 0
}

/// True when `v` is zero.
pub(crate) fn is_zero_u16(v: &u16) -> bool {
    *v == 0
}

/// True when `v` is zero.
pub(crate) fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// True when all bytes are zero.
pub(crate) fn is_zero_bytes<const N: usize>(v: &[u8; N]) -> bool {
    v.iter().all(|&b| b == 0)
}

/// True when `v` is false.
pub(crate) fn is_false(v: &bool) -> bool {
    !*v
}
