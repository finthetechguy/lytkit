//! The pixel buffer a render draws into.

use alloc::vec;
use alloc::vec::Vec;

use lytkit_format::{Rgba, Vec2};

/// A console screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// The upper screen, 400×240.
    Top,
    /// The lower screen, 320×240.
    Bottom,
}

impl Screen {
    /// Width and height in pixels.
    pub fn size(self) -> (usize, usize) {
        match self {
            Screen::Top => (400, 240),
            Screen::Bottom => (320, 240),
        }
    }
}

/// An RGBA8 pixel buffer, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Target {
    fn byte_len(width: usize, height: usize) -> Option<usize> {
        width.checked_mul(height)?.checked_mul(4)
    }

    /// A transparent black buffer.
    ///
    /// # Panics
    ///
    /// Panics if the buffer size exceeds the addressable range.
    pub fn new(width: usize, height: usize) -> Target {
        Target {
            width,
            height,
            pixels: vec![0; Self::byte_len(width, height).expect("render target too large")],
        }
    }

    /// A transparent black buffer the size of a screen.
    pub fn for_screen(screen: Screen) -> Target {
        let (w, h) = screen.size();
        Target::new(w, h)
    }

    /// A buffer that starts with `pixels` (R, G, B, A bytes), or `None` if the length does not match.
    pub fn from_rgba(width: usize, height: usize, pixels: Vec<u8>) -> Option<Target> {
        (pixels.len() == Self::byte_len(width, height)?).then_some(Target {
            width,
            height,
            pixels,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> usize {
        self.height
    }

    /// The pixels as R, G, B, A bytes, top row first.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The pixels for changing.
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    /// The pixel buffer.
    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    /// The pixel at `x`, `y`.
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        [
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ]
    }

    /// Sets every pixel to `color`.
    pub fn clear(&mut self, color: Rgba) {
        for px in self.pixels.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[color.r, color.g, color.b, color.a]);
        }
    }

    /// Makes every pixel opaque. The screen shows colour only, whatever alpha blending left behind.
    pub fn make_opaque(&mut self) {
        for px in self.pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }

    /// The pixel position of a layout point, where layouts have Y up and the origin at the centre.
    pub fn project(&self, p: Vec2) -> [f32; 2] {
        [
            self.width as f32 / 2.0 + p.x,
            self.height as f32 / 2.0 - p.y,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_and_clear() {
        let mut t = Target::for_screen(Screen::Bottom);
        assert_eq!((t.width(), t.height()), (320, 240));
        assert_eq!(t.pixel(5, 5), [0, 0, 0, 0]);
        t.clear(Rgba::new(1, 2, 3, 4));
        assert_eq!(t.pixel(319, 239), [1, 2, 3, 4]);
        t.make_opaque();
        assert_eq!(t.pixel(0, 0), [1, 2, 3, 255]);
        assert!(Target::from_rgba(2, 2, vec![0; 15]).is_none());
        assert!(Target::from_rgba(2, 2, vec![0; 16]).is_some());
    }

    #[test]
    fn overflowing_dimensions_are_rejected() {
        let side = usize::MAX / 2 + 1;
        assert!(Target::from_rgba(side, 2, Vec::new()).is_none());
        assert!(Target::from_rgba(side, 1, Vec::new()).is_none());
        assert!(Target::from_rgba(0, side, Vec::new()).is_some());
    }

    #[test]
    #[should_panic(expected = "render target too large")]
    fn allocation_cannot_wrap_to_zero() {
        Target::new(usize::MAX / 2 + 1, 1);
    }

    #[test]
    fn projection() {
        let t = Target::for_screen(Screen::Top);
        assert_eq!(t.project(Vec2::new(0.0, 0.0)), [200.0, 120.0]);
        assert_eq!(t.project(Vec2::new(-200.0, 120.0)), [0.0, 0.0]);
    }
}
