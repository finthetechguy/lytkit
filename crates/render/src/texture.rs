//! Texture sampling.
//!
//! The GPU sees the whole padded texture, so a texture of `w` × `h` padded to `pw` × `ph` is sampled at
//! `s = u · w / pw` and `t = 1 − v · h / ph`: t runs bottom-up while layout v runs top-down. Wrapping
//! happens at the padded size. Linear filtering uses 8-bit fixed-point weights.

use alloc::sync::Arc;
use alloc::vec::Vec;

use lytkit_format::layout::{Filter, Wrap};
use lytkit_format::{Texture, TextureFormat};
use lytkit_runtime::TexMtx;
use lytkit_texture::{Error, decode, padded_size};

use crate::raster::{ColorRounding, Fragment, Gradient};

/// A decoded texture as the GPU samples it.
///
/// Alpha-only formats read as black with alpha; every other format reads as its decoded colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureImage {
    width: usize,
    height: usize,
    padded_width: usize,
    padded_height: usize,
    format: TextureFormat,
    texels: Vec<[u8; 4]>,
    bc5: Vec<[u16; 2]>,
}

// NVIDIA weights use a denominator of 257 so byte endpoints expand to full UNORM16.
fn nvidia_channel(block: &[u8]) -> [u16; 16] {
    let a = u16::from(block[0]);
    let b = u16::from(block[1]);
    let bits = u64::from_le_bytes(block.try_into().unwrap()) >> 16;
    core::array::from_fn(|i| {
        let index = ((bits >> (3 * i)) & 7) as usize;
        let weight = if a > b {
            [0, 257, 36, 72, 113, 144, 185, 221][index]
        } else {
            match index {
                6 => return 0,
                7 => return u16::MAX,
                _ => [0, 257, 48, 96, 161, 209][index],
            }
        };
        a * (257 - weight) + b * weight
    })
}

impl TextureImage {
    pub(crate) fn for_renderer(texture: &Texture, nvidia: bool) -> Result<Self, Error> {
        let Some(surface) = texture.gx2().filter(|s| nvidia && s.format == 17) else {
            return Self::new(texture);
        };
        let (w, h) = (usize::from(texture.width), usize::from(texture.height));
        let mut bc5 = Vec::new();
        let image = lytkit_texture::gx2::decode_with_bc5(
            &texture.data,
            texture.width,
            texture.height,
            surface,
            |x, y, block| {
                if bc5.is_empty() {
                    bc5.resize(w * h, [0; 2]);
                }
                let r = nvidia_channel(&block[..8]);
                let g = nvidia_channel(&block[8..]);
                for j in 0..4.min(h - y) {
                    for i in 0..4.min(w - x) {
                        let k = j * 4 + i;
                        bc5[(y + j) * w + x + i] = [r[k], g[k]];
                    }
                }
            },
        )?;
        let mut result = Self::from_gx2(image, texture.format)?;
        result.bc5 = bc5;
        Ok(result)
    }

    fn normalized(&self, x: usize, y: usize) -> [f32; 4] {
        if let Some(&[r, g]) = self.bc5.get(y * self.padded_width + x) {
            let r = f32::from(r) / 65535.;
            return [r, r, r, f32::from(g) / 65535.];
        }
        self.texel(x, y).map(|v| f32::from(v) / 255.)
    }

    /// Decodes a texture file.
    pub fn new(texture: &Texture) -> Result<TextureImage, Error> {
        if texture.gx2().is_some() {
            let image = lytkit_texture::decode_texture(texture)?;
            return Self::from_gx2(image, texture.format);
        }
        TextureImage::from_data(
            &texture.data,
            usize::from(texture.width),
            usize::from(texture.height),
            texture.format,
        )
    }

    pub(crate) fn from_gx2(
        image: lytkit_texture::Image,
        format: TextureFormat,
    ) -> Result<Self, Error> {
        let (width, height) = (image.width, image.height);
        if width == 0 || height == 0 {
            return Err(Error::Size { width, height });
        }
        Ok(Self {
            width,
            height,
            bc5: Vec::new(),
            padded_width: width,
            padded_height: height,
            format,
            texels: image.pixels.as_chunks::<4>().0.to_vec(),
        })
    }

    /// Decodes stored pixels of a `width` × `height` texture.
    pub fn from_data(
        data: &[u8],
        width: usize,
        height: usize,
        format: TextureFormat,
    ) -> Result<TextureImage, Error> {
        let (pw, ph) = padded_size(width.max(1), height.max(1), format);
        let image = decode(data, pw, ph, format)?;
        let alpha_only = matches!(format, TextureFormat::A4 | TextureFormat::A8);
        let texels = image
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                if alpha_only {
                    [0, 0, 0, p[3]]
                } else {
                    [p[0], p[1], p[2], p[3]]
                }
            })
            .collect();
        Ok(TextureImage {
            width: width.max(1),
            height: height.max(1),
            bc5: Vec::new(),
            padded_width: pw,
            padded_height: ph,
            format,
            texels,
        })
    }

    pub(crate) fn is_white(&self) -> bool {
        self.texels.len() <= 4096
            && self.bc5.is_empty()
            && self.texels.iter().all(|&t| t == [255; 4])
    }

    /// Width of the image, without padding.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height of the image, without padding.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Width and height with padding.
    pub fn padded_size(&self) -> (usize, usize) {
        (self.padded_width, self.padded_height)
    }

    /// The stored pixel format.
    pub fn format(&self) -> TextureFormat {
        self.format
    }

    /// True for formats with luminance and no alpha.
    pub fn is_luminance(&self) -> bool {
        matches!(self.format, TextureFormat::L4 | TextureFormat::L8)
    }

    /// True for formats with alpha and no colour.
    pub fn is_alpha_only(&self) -> bool {
        matches!(self.format, TextureFormat::A4 | TextureFormat::A8)
    }

    /// The texel at column `x` and row `y` of the padded image, top row first.
    pub fn texel(&self, x: usize, y: usize) -> [u8; 4] {
        self.texels[y * self.padded_width + x]
    }

    /// Samples at layout coordinates `uv`, where (0, 0) is the top left of the image and (1, 1) the
    /// bottom right.
    pub fn sample(&self, uv: [f32; 2], wrap: [Wrap; 2], filter: Filter) -> [u8; 4] {
        self.sample_below(uv, wrap, filter, 0)
    }

    // `below` is in 1/256 of a texel, and only moves linear filtering.
    fn sample_below(&self, uv: [f32; 2], wrap: [Wrap; 2], filter: Filter, below: i64) -> [u8; 4] {
        if !uv[0].is_finite() || !uv[1].is_finite() {
            return [0; 4];
        }
        let (pw, ph) = (self.padded_width as f32, self.padded_height as f32);
        let s = uv[0] * (self.width as f32 / pw);
        let t = 1.0 - uv[1] * (self.height as f32 / ph);
        let (x, y) = (s * pw, t * ph);
        if !is_linear(filter) {
            let col = wrap_index(libm::floorf(x) as i64, self.padded_width, wrap[0]);
            let row = wrap_index(libm::floorf(y) as i64, self.padded_height, wrap[1]);
            return self.texel(col, self.padded_height - 1 - row);
        }
        let fx = (libm::floorf(x * 256.0 - 128.0) as i64).saturating_sub(below);
        let fy = (libm::floorf(y * 256.0 - 128.0) as i64).saturating_sub(below);
        let (ax, ay) = ((fx & 0xff) as u32, (fy & 0xff) as u32);
        let cols = [
            wrap_index(fx >> 8, self.padded_width, wrap[0]),
            wrap_index((fx >> 8) + 1, self.padded_width, wrap[0]),
        ];
        let rows = [
            wrap_index(fy >> 8, self.padded_height, wrap[1]),
            wrap_index((fy >> 8) + 1, self.padded_height, wrap[1]),
        ];
        let wx = [256 - ax, ax];
        let wy = [256 - ay, ay];
        let mut sum = [0u32; 4];
        for (j, &row) in rows.iter().enumerate() {
            for (i, &col) in cols.iter().enumerate() {
                let weight = wx[i] * wy[j];
                let texel = self.texel(col, self.padded_height - 1 - row);
                for c in 0..4 {
                    sum[c] += u32::from(texel[c]) * weight;
                }
            }
        }
        sum.map(|v| ((v + 0x8000) >> 16) as u8)
    }

    fn sample_f32(&self, uv: [f32; 2], wrap: [Wrap; 2], filter: Filter) -> [f32; 4] {
        if !uv[0].is_finite() || !uv[1].is_finite() {
            return [0.0; 4];
        }
        let (pw, ph) = (self.padded_width as f32, self.padded_height as f32);
        let s = uv[0] * (self.width as f32 / pw);
        let t = 1.0 - uv[1] * (self.height as f32 / ph);
        let (x, y) = (s * pw, t * ph);
        if !is_linear(filter) {
            let col = wrap_index(libm::floorf(x) as i64, self.padded_width, wrap[0]);
            let row = wrap_index(libm::floorf(y) as i64, self.padded_height, wrap[1]);
            return self.normalized(col, self.padded_height - 1 - row);
        }
        let fx = x - 0.5;
        let fy = y - 0.5;
        let x0 = libm::floorf(fx);
        let y0 = libm::floorf(fy);
        // A finite coordinate can overflow when scaled to texels.
        let ax = if fx.is_finite() { fx - x0 } else { 0.0 };
        let ay = if fy.is_finite() { fy - y0 } else { 0.0 };
        let cols = [
            wrap_index(x0 as i64, self.padded_width, wrap[0]),
            wrap_index((x0 as i64).saturating_add(1), self.padded_width, wrap[0]),
        ];
        let rows = [
            wrap_index(y0 as i64, self.padded_height, wrap[1]),
            wrap_index((y0 as i64).saturating_add(1), self.padded_height, wrap[1]),
        ];
        let weights = if self.bc5.is_empty() {
            [
                [(1. - ax) * (1. - ay), ax * (1. - ay)],
                [(1. - ax) * ay, ax * ay],
            ]
        } else {
            // Round the cross term once so the four weights still sum to one.
            let x = libm::roundf(ax * 256.);
            let y = libm::roundf(ay * 256.);
            let xy = libm::roundf(x * y / 256.);
            [[256. - x - y + xy, x - xy], [y - xy, xy]].map(|row| row.map(|w| w / 256.))
        };
        let mut sum = [0.0f32; 4];
        for (j, &row) in rows.iter().enumerate() {
            for (i, &col) in cols.iter().enumerate() {
                let texel = self.normalized(col, self.padded_height - 1 - row);
                for c in 0..4 {
                    sum[c] += texel[c] * weights[j][i];
                }
            }
        }
        sum
    }
}

fn is_linear(filter: Filter) -> bool {
    match filter {
        Filter::Near => false,
        Filter::Linear => true,
        Filter::Other(v) => v & 1 != 0,
    }
}

fn wrap_index(i: i64, size: usize, mode: Wrap) -> usize {
    let size = size as i64;
    if (0..size).contains(&i) {
        return i as usize;
    }
    let i = match mode {
        Wrap::Repeat => i.rem_euclid(size),
        Wrap::Mirror => {
            let m = i.rem_euclid(size * 2);
            if m < size { m } else { size * 2 - 1 - m }
        }
        Wrap::Clamp | Wrap::Other(_) => i.clamp(0, size - 1),
    };
    i as usize
}

/// One texture map of a material, ready to sample.
#[derive(Debug, Clone)]
pub struct Sampler {
    /// The texture; `None` reads as transparent black.
    pub image: Option<Arc<TextureImage>>,
    /// Wrap modes along S and T.
    pub wrap: [Wrap; 2],
    /// Filter when the texture is shrunk.
    pub min_filter: Filter,
    /// Filter when the texture is enlarged.
    pub mag_filter: Filter,
    /// Which of the pane's texture coordinate sets to read.
    pub uv_set: usize,
    /// The texture transform; `None` for none.
    pub matrix: Option<TexMtx>,
}

impl Sampler {
    /// A sampler for `image` with the settings of a material's texture map.
    pub fn new(
        image: Option<Arc<TextureImage>>,
        map: &lytkit_format::layout::TexMap,
        uv_set: usize,
        matrix: TexMtx,
    ) -> Sampler {
        Sampler {
            image,
            wrap: [map.wrap_s, map.wrap_t],
            min_filter: map.min_filter,
            mag_filter: map.mag_filter,
            uv_set: if uv_set > 2 { 0 } else { uv_set },
            matrix: (matrix != TexMtx::IDENTITY).then_some(matrix),
        }
    }

    /// Samples the texture for a fragment. The magnification filter applies when one texel covers at
    /// least one pixel.
    pub fn sample(&self, frag: &Fragment) -> [u8; 4] {
        self.sample_rounded(frag, ColorRounding::Nearest)
    }

    pub(crate) fn sample_shifted_f32(
        &self,
        mut uv: [f32; 2],
        mut g: Gradient,
        shift: [f32; 2],
    ) -> [f32; 4] {
        let Some(image) = &self.image else {
            return [0.0; 4];
        };
        if let Some(m) = &self.matrix {
            let p = m.apply(lytkit_format::Vec2::new(uv[0], uv[1]));
            uv = [p.x, p.y];
            g = transform_gradient(m, g);
        }
        let filter = if self.mag_filter == self.min_filter || texels_per_pixel(g, image) <= 1.0001 {
            self.mag_filter
        } else {
            self.min_filter
        };
        image.sample_f32([uv[0] + shift[0], uv[1] + shift[1]], self.wrap, filter)
    }

    pub(crate) fn sample_rounded(&self, frag: &Fragment, rounding: ColorRounding) -> [u8; 4] {
        let Some(image) = &self.image else {
            return [0; 4];
        };
        let set = self.uv_set.min(2);
        let mut uv = frag.uv[set];
        let mut g = frag.gradients[set];
        if let Some(m) = &self.matrix {
            let p = m.apply(lytkit_format::Vec2::new(uv[0], uv[1]));
            uv = [p.x, p.y];
            g = transform_gradient(m, g);
        }
        let filter = if self.mag_filter == self.min_filter || texels_per_pixel(g, image) <= 1.0001 {
            self.mag_filter
        } else {
            self.min_filter
        };
        let below = match rounding {
            ColorRounding::Nearest => 0,
            ColorRounding::Truncate => 2,
        };
        image.sample_below(uv, self.wrap, filter, below)
    }
}

fn transform_gradient(m: &TexMtx, g: Gradient) -> Gradient {
    let m = &m.m;
    Gradient {
        du_dx: m[0][0] * g.du_dx + m[0][1] * g.dv_dx,
        dv_dx: m[1][0] * g.du_dx + m[1][1] * g.dv_dx,
        du_dy: m[0][0] * g.du_dy + m[0][1] * g.dv_dy,
        dv_dy: m[1][0] * g.du_dy + m[1][1] * g.dv_dy,
    }
}

fn texels_per_pixel(g: Gradient, image: &TextureImage) -> f32 {
    let (w, h) = (image.width as f32, image.height as f32);
    let fx = (g.du_dx * w).abs().max((g.dv_dx * h).abs());
    let fy = (g.du_dy * w).abs().max((g.dv_dy * h).abs());
    fx.max(fy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use lytkit_format::Vec2;
    use lytkit_format::layout::{TexMap, TexSrt};
    use lytkit_texture::{Image, encode};

    const CLAMP: [Wrap; 2] = [Wrap::Clamp, Wrap::Clamp];

    #[test]
    fn large_linear_coordinates_clamp_to_the_edge() {
        let t = ramp(8, 8);
        for (uv, expected) in [
            ([-1e25, 1e25], [0, 70, 7, 255]),
            ([1e25, -1e25], [70, 0, 7, 255]),
            ([f32::MAX, -f32::MAX], [70, 0, 7, 255]),
        ] {
            assert_eq!(t.sample_below(uv, CLAMP, Filter::Linear, 2), expected);
            assert_eq!(
                t.sample_f32(uv, CLAMP, Filter::Linear),
                expected.map(|c| f32::from(c) / 255.)
            );
        }
    }

    #[test]
    fn console_rounding_reads_lower() {
        let image = Arc::new(ramp(8, 8));
        let sampler = Sampler {
            image: Some(image),
            wrap: CLAMP,
            min_filter: Filter::Linear,
            mag_filter: Filter::Linear,
            uv_set: 0,
            matrix: None,
        };
        // The centre of the texel in column 2, fifth from the bottom.
        let frag = Fragment {
            x: 0,
            y: 0,
            color: [0; 4],
            uv: [[2.5 / 8.0, 3.5 / 8.0]; 3],
            gradients: [Gradient::default(); 3],
        };
        let near = sampler.sample_rounded(&frag, ColorRounding::Nearest);
        assert_eq!(near, [20, 30, 7, 255]);
        let console = sampler.sample_rounded(&frag, ColorRounding::Truncate);
        assert!(
            console[0] <= near[0] && console[1] >= near[1],
            "{console:?}"
        );
    }

    #[test]
    fn bc5_endpoint_weights() {
        let mut block = (0..8)
            .fold(0u64, |bits, i| bits | (i << (16 + 3 * i)))
            .to_le_bytes();
        block[1] = 1;
        assert_eq!(
            nvidia_channel(&block)[..8],
            [0, 257, 48, 96, 161, 209, 0, 65535]
        );
        block.swap(0, 1);
        assert_eq!(
            nvidia_channel(&block)[..8],
            [257, 0, 221, 185, 144, 113, 72, 36]
        );
    }

    /// An RGBA8 texture of `w` × `h` whose padded texel at (x, y) is (x·10, y·10, 7, 255).
    fn ramp(w: usize, h: usize) -> TextureImage {
        let (pw, ph) = padded_size(w, h, TextureFormat::Rgba8);
        let mut img = Image::new(pw, ph);
        for y in 0..ph {
            for x in 0..pw {
                img.set_pixel(x, y, [(x * 10) as u8, (y * 10) as u8, 7, 255]);
            }
        }
        let data = encode(&img, TextureFormat::Rgba8).unwrap();
        TextureImage::from_data(&data, w, h, TextureFormat::Rgba8).unwrap()
    }

    /// The layout coordinate of the centre of texel `i` along a side of `n` texels.
    fn centre(i: usize, n: usize) -> f32 {
        (i as f32 + 0.5) / n as f32
    }

    #[test]
    fn nearest_reads_texel_centres() {
        let t = ramp(16, 8);
        for (x, y) in [(0, 0), (15, 7), (3, 5)] {
            let uv = [centre(x, 16), centre(y, 8)];
            assert_eq!(t.sample(uv, CLAMP, Filter::Near), t.texel(x, y));
        }
    }

    #[test]
    fn linear_is_exact_at_centres_and_blends_between() {
        let t = ramp(16, 16);
        let uv = [centre(4, 16), centre(9, 16)];
        assert_eq!(t.sample(uv, CLAMP, Filter::Linear), [40, 90, 7, 255]);
        let mid = [5.0 / 16.0, centre(9, 16)];
        assert_eq!(t.sample(mid, CLAMP, Filter::Linear), [45, 90, 7, 255]);
        let quarter = [centre(4, 16) + 0.25 / 16.0, 10.0 / 16.0];
        assert_eq!(t.sample(quarter, CLAMP, Filter::Linear), [43, 95, 7, 255]);
    }

    #[test]
    fn npot_textures_wrap_at_the_padded_size() {
        // 12 × 6 pads to 16 × 8: v reaches the real bottom row at 1, and the padding beyond it.
        let t = ramp(12, 6);
        assert_eq!(t.padded_size(), (16, 8));
        assert_eq!(
            t.sample([centre(11, 12), centre(5, 6)], CLAMP, Filter::Near),
            t.texel(11, 5)
        );
        let past = [1.0 + 0.5 / 12.0, centre(0, 6)];
        assert_eq!(t.sample(past, CLAMP, Filter::Near), t.texel(12, 0));
        let repeat = [Wrap::Repeat, Wrap::Clamp];
        assert_eq!(
            t.sample([2.0, centre(0, 6)], repeat, Filter::Near),
            t.texel(8, 0)
        );
    }

    #[test]
    fn wrap_modes() {
        assert_eq!(wrap_index(-1, 8, Wrap::Clamp), 0);
        assert_eq!(wrap_index(9, 8, Wrap::Clamp), 7);
        assert_eq!(wrap_index(-1, 8, Wrap::Repeat), 7);
        assert_eq!(wrap_index(17, 8, Wrap::Repeat), 1);
        assert_eq!(wrap_index(8, 8, Wrap::Mirror), 7);
        assert_eq!(wrap_index(-1, 8, Wrap::Mirror), 0);
        assert_eq!(wrap_index(15, 8, Wrap::Mirror), 0);
        assert_eq!(wrap_index(16, 8, Wrap::Mirror), 0);
        assert_eq!(wrap_index(-9, 8, Wrap::Other(3)), 0);
    }

    #[test]
    fn mirror_reverses_every_other_copy() {
        let t = ramp(8, 8);
        let mirror = [Wrap::Mirror, Wrap::Clamp];
        let a = t.sample([1.0 + centre(1, 8), centre(0, 8)], mirror, Filter::Near);
        assert_eq!(a, t.texel(6, 0));
    }

    #[test]
    fn alpha_formats_read_black() {
        let data = vec![0x55; 32];
        let t = TextureImage::from_data(&data, 8, 8, TextureFormat::A4).unwrap();
        assert!(t.is_alpha_only());
        let px = t.sample([0.5, 0.5], CLAMP, Filter::Near);
        assert_eq!(&px[..3], &[0, 0, 0]);
        assert_eq!(px[3], 0x55);
        let l = TextureImage::from_data(&data, 8, 8, TextureFormat::L4).unwrap();
        assert!(l.is_luminance());
        assert_eq!(
            l.sample([0.5, 0.5], CLAMP, Filter::Near),
            [0x55, 0x55, 0x55, 255]
        );
    }

    #[test]
    fn bad_coordinates_read_zero() {
        let t = ramp(8, 8);
        assert_eq!(t.sample([f32::NAN, 0.0], CLAMP, Filter::Linear), [0; 4]);
        assert_eq!(t.sample([0.0, f32::INFINITY], CLAMP, Filter::Near), [0; 4]);
        assert_eq!(
            t.sample([1e30, -1e30], CLAMP, Filter::Linear),
            t.texel(7, 0)
        );
    }

    fn map(min: Filter, mag: Filter) -> TexMap {
        TexMap {
            texture: 0,
            wrap_s: Wrap::Clamp,
            wrap_t: Wrap::Clamp,
            min_filter: min,
            mag_filter: mag,
            high_bits: [0; 2],
        }
    }

    fn frag(uv: [f32; 2], per_pixel: f32) -> Fragment {
        let g = Gradient {
            du_dx: per_pixel,
            dv_dx: 0.0,
            du_dy: 0.0,
            dv_dy: per_pixel,
        };
        Fragment {
            x: 0,
            y: 0,
            color: [255; 4],
            uv: [uv, [0.0; 2], uv],
            gradients: [g; 3],
        }
    }

    #[test]
    fn filter_follows_magnification() {
        let t = Arc::new(ramp(16, 16));
        let s = Sampler::new(
            Some(t.clone()),
            &map(Filter::Near, Filter::Linear),
            0,
            TexMtx::IDENTITY,
        );
        let uv = [5.0 / 16.0, centre(9, 16)];
        // Half a texel per pixel enlarges the texture; two texels per pixel shrink it.
        assert_eq!(s.sample(&frag(uv, 0.5 / 16.0)), [45, 90, 7, 255]);
        assert_eq!(s.sample(&frag(uv, 2.0 / 16.0)), t.texel(5, 9));
    }

    #[test]
    fn sets_and_matrices() {
        let t = Arc::new(ramp(16, 16));
        let srt = TexSrt {
            translate: Vec2::new(0.25, 0.0),
            rotate: 0.0,
            scale: Vec2::new(1.0, 1.0),
        };
        let shifted = Sampler::new(
            Some(t.clone()),
            &map(Filter::Near, Filter::Near),
            2,
            TexMtx::from_srt(&srt),
        );
        let uv = [centre(1, 16), centre(3, 16)];
        assert_eq!(shifted.sample(&frag(uv, 0.1)), t.texel(5, 3));
        let set1 = Sampler::new(
            Some(t.clone()),
            &map(Filter::Near, Filter::Near),
            1,
            TexMtx::IDENTITY,
        );
        assert_eq!(set1.sample(&frag(uv, 0.1)), t.texel(0, 0));
        assert!(set1.matrix.is_none());
        let none = Sampler::new(None, &map(Filter::Near, Filter::Near), 7, TexMtx::IDENTITY);
        assert_eq!(none.uv_set, 0);
        assert_eq!(none.sample(&frag(uv, 0.1)), [0; 4]);
    }
}
