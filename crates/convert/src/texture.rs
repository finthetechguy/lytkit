//! Convert BCLIM textures to and from PNG.

use std::io::Cursor;

use lytkit_format::{Endian, FileHeader, FileKind, Flavor, Texture, TextureFormat};
use lytkit_texture::{Image, decode_texture, encode};
use png::{BitDepth, ColorType, Decoder, Encoder, Transformations};

use crate::Error;

const DEFAULT_CLIM_VERSION: u32 = 0x0202_0000;
const DEFAULT_IMAG_SIZE: u32 = 0x10;

const FORMAT_NAMES: [(&str, TextureFormat); 14] = [
    ("l8", TextureFormat::L8),
    ("a8", TextureFormat::A8),
    ("la4", TextureFormat::La4),
    ("la8", TextureFormat::La8),
    ("hilo8", TextureFormat::HiLo8),
    ("rgb565", TextureFormat::Rgb565),
    ("rgb8", TextureFormat::Rgb8),
    ("rgba5551", TextureFormat::Rgba5551),
    ("rgba4", TextureFormat::Rgba4),
    ("rgba8", TextureFormat::Rgba8),
    ("l4", TextureFormat::L4),
    ("a4", TextureFormat::A4),
    ("etc1", TextureFormat::Etc1),
    ("etc1a4", TextureFormat::Etc1A4),
];

/// The lowercase name of a texture format, or `None` for an unknown value.
pub fn format_name(format: TextureFormat) -> Option<&'static str> {
    FORMAT_NAMES
        .iter()
        .find(|(_, f)| *f == format)
        .map(|(n, _)| *n)
}

/// The texture format with this name, ignoring case.
pub fn format_from_name(name: &str) -> Option<TextureFormat> {
    FORMAT_NAMES
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, f)| *f)
}

fn encode_error(e: png::EncodingError) -> Error {
    Error::Png(format!("encode failed: {e}"))
}

fn decode_error(e: png::DecodingError) -> Error {
    Error::Png(format!("decode failed: {e}"))
}

fn unsupported_color(color: ColorType, depth: BitDepth) -> Error {
    Error::Unsupported(format!("PNG colour {color:?} with bit depth {depth:?}"))
}

/// Whether writing `image` as `format` turns visible colour into grey or nothing.
pub fn loses_colour(image: &Image, format: TextureFormat) -> bool {
    use TextureFormat::{A4, A8, L4, L8, La4, La8};
    matches!(format, L8 | L4 | La8 | La4 | A8 | A4)
        && image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|&[r, g, b, a]| a != 0 && (r != g || g != b))
}

/// Encodes an RGBA8 image as PNG bytes.
pub fn encode_png(image: &Image) -> Result<Vec<u8>, Error> {
    let need = image
        .width
        .checked_mul(image.height)
        .and_then(|n| n.checked_mul(4))
        .ok_or(Error::InvalidSize {
            width: image.width,
            height: image.height,
        })?;
    if image.pixels.len() < need {
        return Err(Error::ShortImage {
            need,
            have: image.pixels.len(),
        });
    }
    let width = u32::try_from(image.width).map_err(|_| Error::InvalidSize {
        width: image.width,
        height: image.height,
    })?;
    let height = u32::try_from(image.height).map_err(|_| Error::InvalidSize {
        width: image.width,
        height: image.height,
    })?;
    let mut out = Vec::new();
    {
        let mut encoder = Encoder::new(&mut out, width, height);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(encode_error)?;
        writer
            .write_image_data(&image.pixels[..need])
            .map_err(encode_error)?;
    }
    Ok(out)
}

/// Decodes PNG bytes into an RGBA8 image.
pub fn decode_png(data: &[u8]) -> Result<Image, Error> {
    let mut decoder = Decoder::new(Cursor::new(data));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(decode_error)?;
    let buf_len = reader.output_buffer_size().ok_or(Error::InvalidSize {
        width: 0,
        height: 0,
    })?;
    let mut buf = vec![0; buf_len];
    let info = reader.next_frame(&mut buf).map_err(decode_error)?;
    if info.bit_depth != BitDepth::Eight {
        return Err(unsupported_color(info.color_type, info.bit_depth));
    }
    let width = info.width as usize;
    let height = info.height as usize;
    let raw = &buf[..info.buffer_size()];
    let pixels = match info.color_type {
        ColorType::Rgba => raw.to_vec(),
        ColorType::Rgb => raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        ColorType::Grayscale => raw.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        ColorType::GrayscaleAlpha => raw
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[0], c[0], c[1]])
            .collect(),
        other => return Err(unsupported_color(other, info.bit_depth)),
    };
    Ok(Image {
        width,
        height,
        pixels,
    })
}

/// Decodes a texture to PNG bytes.
pub fn texture_to_png(texture: &Texture) -> Result<Vec<u8>, Error> {
    let image = decode_texture(texture)?;
    encode_png(&image)
}

/// Reads a BCLIM file and decodes it to PNG bytes.
pub fn bclim_to_png(data: &[u8]) -> Result<Vec<u8>, Error> {
    let texture = Texture::read(data)?;
    texture_to_png(&texture)
}

/// Encodes PNG bytes as a texture in `format`.
pub fn png_to_texture(png_data: &[u8], format: TextureFormat) -> Result<Texture, Error> {
    let image = decode_png(png_data)?;
    let (width, height) = texture_dims(&image)?;
    let data = encode(&image, format)?;
    Ok(Texture {
        header: default_header(),
        imag_size: DEFAULT_IMAG_SIZE,
        width,
        height,
        format,
        data,
    })
}

/// Encodes PNG bytes as a BCLIM file in `format`.
pub fn png_to_bclim(png_data: &[u8], format: TextureFormat) -> Result<Vec<u8>, Error> {
    Ok(png_to_texture(png_data, format)?.write()?)
}

/// Builds a replacement texture from PNG bytes while keeping footer fields from `original`.
///
/// Uses `original.format` when `format` is `None`.
pub fn replace_texture(
    original: &Texture,
    png_data: &[u8],
    format: Option<TextureFormat>,
) -> Result<Texture, Error> {
    if original.header.magic == *b"FLIM" {
        return Err(Error::Unsupported("BFLIM texture replacement".into()));
    }
    let target_format = format.unwrap_or(original.format);
    let image = decode_png(png_data)?;
    let (width, height) = texture_dims(&image)?;
    let data = encode(&image, target_format)?;
    Ok(Texture {
        header: original.header.clone(),
        imag_size: original.imag_size,
        width,
        height,
        format: target_format,
        data,
    })
}

/// Replaces a BCLIM file with PNG bytes while keeping footer fields from `original`.
///
/// Uses the original texture format when `format` is `None`.
pub fn replace_bclim(
    original: &[u8],
    png_data: &[u8],
    format: Option<TextureFormat>,
) -> Result<Vec<u8>, Error> {
    let orig = Texture::read(original)?;
    Ok(replace_texture(&orig, png_data, format)?.write()?)
}

fn texture_dims(image: &Image) -> Result<(u16, u16), Error> {
    let width = u16::try_from(image.width).map_err(|_| Error::InvalidSize {
        width: image.width,
        height: image.height,
    })?;
    let height = u16::try_from(image.height).map_err(|_| Error::InvalidSize {
        width: image.width,
        height: image.height,
    })?;
    Ok((width, height))
}

fn default_header() -> FileHeader {
    FileHeader {
        magic: FileKind::Texture.magic(Flavor::Ctr),
        endian: Endian::Little,
        version: DEFAULT_CLIM_VERSION,
        reserved: 0,
        extra: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TextureFormat::*;
    use lytkit_texture::decode;

    const NON_ETC_FORMATS: [TextureFormat; 12] = [
        Rgba8, Rgb8, Rgba5551, Rgb565, Rgba4, La8, HiLo8, L8, A8, La4, L4, A4,
    ];

    fn sample(width: usize, height: usize) -> Image {
        let mut image = Image::new(width, height);
        for (i, p) in image.pixels.iter_mut().enumerate() {
            *p = (i * 37 + i / 7) as u8;
        }
        image
    }

    #[test]
    fn png_bclim_png_lossless_for_all_non_etc_formats() {
        let base = sample(13, 21);
        for format in NON_ETC_FORMATS {
            let quantized = decode(&encode(&base, format).unwrap(), 13, 21, format).unwrap();
            let png_in = encode_png(&quantized).unwrap();
            let bclim = png_to_bclim(&png_in, format).unwrap();
            let png_out = bclim_to_png(&bclim).unwrap();
            assert_eq!(png_out, png_in, "{format:?}");
            assert_eq!(decode_png(&png_out).unwrap(), quantized, "{format:?}");
        }
    }

    #[test]
    fn replace_keeps_footer_fields_and_length() {
        let base = sample(13, 21);
        let original = Texture {
            header: FileHeader {
                magic: *b"CLIM",
                endian: Endian::Little,
                version: 0x0201_0000,
                reserved: 0x1234,
                extra: Vec::new(),
            },
            imag_size: 0x10,
            width: 13,
            height: 21,
            format: Rgba5551,
            data: encode(&base, Rgba5551).unwrap(),
        };
        let orig_bytes = original.write().unwrap();
        let png_in = encode_png(&sample(13, 21)).unwrap();

        let replaced_bytes = replace_bclim(&orig_bytes, &png_in, None).unwrap();
        assert_eq!(replaced_bytes.len(), orig_bytes.len());
        let replaced = Texture::read(&replaced_bytes).unwrap();
        assert_eq!(replaced.header, original.header);
        assert_eq!(replaced.imag_size, original.imag_size);
        assert_eq!(replaced.format, original.format);
        assert_eq!(replaced.width, original.width);
        assert_eq!(replaced.height, original.height);

        let reformat_bytes = replace_bclim(&orig_bytes, &png_in, Some(Rgba8)).unwrap();
        let reformat = Texture::read(&reformat_bytes).unwrap();
        assert_eq!(reformat.header, original.header);
        assert_eq!(reformat.imag_size, original.imag_size);
        assert_eq!(reformat.format, Rgba8);
    }

    #[test]
    fn decodes_rgb_and_grayscale_png() {
        let mut rgb_png = Vec::new();
        {
            let mut encoder = Encoder::new(&mut rgb_png, 2, 1);
            encoder.set_color(ColorType::Rgb);
            encoder.set_depth(BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[10, 20, 30, 40, 50, 60])
                .unwrap();
        }
        let img = decode_png(&rgb_png).unwrap();
        assert_eq!(img.pixels, [10, 20, 30, 255, 40, 50, 60, 255]);

        let mut gray_png = Vec::new();
        {
            let mut encoder = Encoder::new(&mut gray_png, 2, 1);
            encoder.set_color(ColorType::Grayscale);
            encoder.set_depth(BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[12, 200])
                .unwrap();
        }
        let img = decode_png(&gray_png).unwrap();
        assert_eq!(img.pixels, [12, 12, 12, 255, 200, 200, 200, 255]);
    }

    #[test]
    fn encodes_and_decodes_etc_formats() {
        let src = sample(13, 21);
        let png_in = encode_png(&src).unwrap();
        for format in [Etc1, Etc1A4] {
            let bclim = png_to_bclim(&png_in, format).unwrap();
            let png_out = bclim_to_png(&bclim).unwrap();
            let decoded = decode_png(&png_out).unwrap();
            assert_eq!((decoded.width, decoded.height), (13, 21), "{format:?}");
        }
    }
}
