//! Window panes: a content area with frames drawn around it.
//!
//! Frame thickness comes from the frame textures: the top left frame's texture gives the left and top
//! sizes, and the bottom right one the right and bottom sizes. With one frame, its texture is used for
//! all four corners, flipped into place. With four frames, each corner has its own texture. Both
//! place the corners in a pinwheel, each piece stretching its inner edge by clamping. With eight frames,
//! the corners keep their size and the edges stretch between them. The content fills the area inside
//! the frames, grown by the inflation values.

use alloc::vec::Vec;

use lytkit_format::layout::Window;
use lytkit_format::{Rgba, TexCoords, Vec2};

use crate::draw::Rect;

/// Frame slots in file order.
const LT: usize = 0;
const RT: usize = 1;
const LB: usize = 2;
const RB: usize = 3;
const L: usize = 4;
const R: usize = 5;
const T: usize = 6;
const B: usize = 7;

/// Frame flips, as `wnd1` numbers them.
const FLIP_H: u8 = 1;
const FLIP_V: u8 = 2;
const ROTATE_90: u8 = 3;
const ROTATE_180: u8 = 4;
const ROTATE_270: u8 = 5;

/// One quad of a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Piece {
    /// Index of the material it draws with.
    pub(crate) material: usize,
    /// Where it goes, in the pane's space.
    pub(crate) rect: Rect,
    /// Texture coordinate sets of the top left, top right, bottom left and bottom right corners.
    pub(crate) uv: [[[f32; 2]; 3]; 4],
    /// Colours of the same corners.
    pub(crate) colors: [Rgba; 4],
}

/// Texture coordinates of the top left, top right, bottom left and bottom right corners.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Corners([[f32; 2]; 4]);

impl Corners {
    fn new(u0: f32, v0: f32, u1: f32, v1: f32) -> Corners {
        Corners([[u0, v0], [u1, v0], [u0, v1], [u1, v1]])
    }

    fn flip(self, flip: u8) -> Corners {
        Corners(self.0.map(|[u, v]| match flip {
            FLIP_H => [1.0 - u, v],
            FLIP_V => [u, 1.0 - v],
            ROTATE_90 => [v, 1.0 - u],
            ROTATE_180 => [1.0 - u, 1.0 - v],
            ROTATE_270 => [1.0 - v, u],
            _ => [u, v],
        }))
    }

    fn sets(self) -> [[[f32; 2]; 3]; 4] {
        self.0.map(|uv| [uv; 3])
    }
}

fn channels(c: Rgba) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

/// The quads of a window of `size` whose top left corner is at `top_left`, content first.
///
/// `colors` are the content's corner colours, and `frame_size` gives the texture size of a material.
pub(crate) fn pieces(
    win: &Window,
    top_left: Vec2,
    size: Vec2,
    colors: [Rgba; 4],
    frame_size: &mut dyn FnMut(usize) -> Vec2,
) -> Vec<Piece> {
    let mut out = Vec::new();
    let (left, top, w, h) = (top_left.x, top_left.y, size.x, size.y);
    let mut count = win.frames.len();
    if !matches!(count, 0 | 1 | 4 | 8) {
        count = count.min(1);
    }
    let frames = &win.frames[..count];
    let frame_material = |i: usize| usize::from(frames[i].material);

    let (mut fl, mut ft, mut fr, mut fb) = (0.0, 0.0, 0.0, 0.0);
    if count >= 1 {
        let lt = frame_size(frame_material(LT));
        (fl, ft) = (lt.x, lt.y);
        if count == 1 {
            (fr, fb) = (fl, ft);
        } else {
            let rb = frame_size(frame_material(RB));
            (fr, fb) = (rb.x, rb.y);
        }
    }

    let one_material = win.flags & 1 != 0;
    let spread_colors = win.flags & 2 != 0;
    let kind = win.flags >> 2 & 3;
    let no_content = win.flags & 0x10 != 0;
    let content_material = usize::from(win.content.material);

    if !no_content && kind != 2 {
        let [il, ir, it, ib] = win.inflation;
        let sets = [0, 1, 2].map(|s| {
            win.content
                .tex_coords
                .get(s)
                .copied()
                .unwrap_or(crate::draw::UNIT_COORDS)
        });
        let corner = |c: fn(&TexCoords) -> Vec2| sets.map(|s| [c(&s).x, c(&s).y]);
        out.push(Piece {
            material: content_material,
            rect: Rect {
                left: left + fl - il,
                top: top - ft + it,
                width: w - fl - fr + il + ir,
                height: h - ft - fb + it + ib,
            },
            uv: [
                corner(|s| s.top_left),
                corner(|s| s.top_right),
                corner(|s| s.bottom_left),
                corner(|s| s.bottom_right),
            ],
            colors,
        });
    }
    if count == 0 {
        return out;
    }

    // Frames are white, or take the content colours spread over the whole window.
    let color_at = |x: f32, y: f32| -> Rgba {
        if !spread_colors {
            return Rgba::WHITE;
        }
        let u = if w == 0.0 {
            0.0
        } else {
            ((x - left) / w).clamp(0.0, 1.0)
        };
        let v = if h == 0.0 {
            0.0
        } else {
            ((top - y) / h).clamp(0.0, 1.0)
        };
        let ch = |i: usize| -> u8 {
            let c = |k: usize| f32::from(channels(colors[k])[i]);
            let a = c(0) * (1.0 - u) + c(1) * u;
            let b = c(2) * (1.0 - u) + c(3) * u;
            libm::rintf(a * (1.0 - v) + b * v).clamp(0.0, 255.0) as u8
        };
        Rgba::new(ch(0), ch(1), ch(2), ch(3))
    };

    let mut piece = |slot: usize, x: f32, y: f32, pw: f32, ph: f32, uv: Corners, implicit: u8| {
        if pw <= 0.0 || ph <= 0.0 {
            return;
        }
        let frame = &frames[if count == 1 { 0 } else { slot }];
        let material = if one_material {
            content_material
        } else {
            usize::from(frame.material)
        };
        out.push(Piece {
            material,
            rect: Rect {
                left: x,
                top: y,
                width: pw,
                height: ph,
            },
            uv: uv.flip(implicit).flip(frame.flip).sets(),
            colors: [
                color_at(x, y),
                color_at(x + pw, y),
                color_at(x, y - ph),
                color_at(x + pw, y - ph),
            ],
        });
    };

    if count == 8 {
        let one = Corners::new(0.0, 0.0, 1.0, 1.0);
        let (mid_w, mid_h) = (w - fl - fr, h - ft - fb);
        piece(LT, left, top, fl, ft, one, 0);
        piece(T, left + fl, top, mid_w, ft, one, 0);
        piece(RT, left + w - fr, top, fr, ft, one, 0);
        piece(L, left, top - ft, fl, mid_h, one, 0);
        piece(R, left + w - fr, top - ft, fr, mid_h, one, 0);
        piece(LB, left, top - h + fb, fl, fb, one, 0);
        piece(B, left + fl, top - h + fb, mid_w, fb, one, 0);
        piece(RB, left + w - fr, top - h + fb, fr, fb, one, 0);
        return out;
    }

    let single = count == 1;
    let mut tex = |slot: usize| {
        if single {
            Vec2::new(fl, ft)
        } else {
            frame_size(frame_material(slot))
        }
    };
    let div = |a: f32, b: f32| if b == 0.0 { 0.0 } else { a / b };
    let implicit = |flip: u8| if single { flip } else { 0 };

    let t = tex(LT);
    let (pw, ph) = (w - fr, ft);
    let uv = Corners::new(0.0, 0.0, div(pw, t.x), div(ph, t.y));
    piece(LT, left, top, pw, ph, uv, 0);

    let t = tex(RT);
    let (pw, ph) = (fr, h - fb);
    let uv = Corners::new(0.0, 0.0, div(pw, t.x), div(ph, t.y));
    piece(RT, left + w - fr, top, pw, ph, uv, implicit(FLIP_H));

    let t = tex(RB);
    let (pw, ph) = (w - fl, fb);
    let uv = Corners::new(1.0 - div(pw, t.x), 0.0, 1.0, div(ph, t.y));
    piece(
        RB,
        left + fl,
        top - (h - fb),
        pw,
        ph,
        uv,
        implicit(ROTATE_180),
    );

    let t = tex(LB);
    let (pw, ph) = (fl, h - ft);
    let uv = Corners::new(0.0, 1.0 - div(ph, t.y), div(pw, t.x), 1.0);
    piece(LB, left, top - ft, pw, ph, uv, implicit(FLIP_V));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use lytkit_format::layout::{WindowContent, WindowFrame};

    fn window(frames: usize, flags: u8) -> Window {
        Window {
            inflation: [1.0, 2.0, 3.0, 4.0],
            flags,
            reserved: [0; 2],
            content: WindowContent {
                vertex_colors: [Rgba::WHITE; 4],
                material: 9,
                reserved: 0,
                tex_coords: vec![],
            },
            frames: (0..frames)
                .map(|i| WindowFrame {
                    material: i as u16,
                    flip: 0,
                    reserved: 0,
                })
                .collect(),
        }
    }

    fn run(win: &Window) -> Vec<Piece> {
        let colors = [
            Rgba::new(0, 0, 0, 255),
            Rgba::new(255, 0, 0, 255),
            Rgba::new(0, 255, 0, 255),
            Rgba::new(0, 0, 255, 255),
        ];
        // Material m has a frame texture of (m + 8) × (m + 4).
        let mut size = |m: usize| Vec2::new(m as f32 + 8.0, m as f32 + 4.0);
        pieces(
            win,
            Vec2::new(-50.0, 20.0),
            Vec2::new(100.0, 40.0),
            colors,
            &mut size,
        )
    }

    fn rect(p: &Piece) -> [f32; 4] {
        [p.rect.left, p.rect.top, p.rect.width, p.rect.height]
    }

    #[test]
    fn content_only() {
        let p = run(&window(0, 0));
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].material, 9);
        assert_eq!(rect(&p[0]), [-51.0, 23.0, 103.0, 47.0]);
        assert_eq!(p[0].uv[3], [[1.0, 1.0]; 3]);
    }

    #[test]
    fn content_can_be_left_out() {
        assert!(run(&window(0, 0x10)).is_empty());
        assert!(run(&window(0, 2 << 2)).is_empty());
        assert_eq!(run(&window(1, 0x10)).len(), 4);
    }

    #[test]
    fn one_frame_pinwheel() {
        let p = run(&window(1, 0));
        assert_eq!(p.len(), 5);
        // The frame texture is 8 × 4, so the content sits 8 in and 4 down on every side.
        assert_eq!(
            rect(&p[0]),
            [
                -50.0 + 8.0 - 1.0,
                20.0 - 4.0 + 3.0,
                100.0 - 16.0 + 3.0,
                40.0 - 8.0 + 7.0
            ]
        );
        assert_eq!(rect(&p[1]), [-50.0, 20.0, 92.0, 4.0]);
        assert_eq!(rect(&p[2]), [42.0, 20.0, 8.0, 36.0]);
        assert_eq!(rect(&p[3]), [-42.0, -16.0, 92.0, 4.0]);
        assert_eq!(rect(&p[4]), [-50.0, 16.0, 8.0, 36.0]);
        // The top left piece stretches by clamping past its texture.
        assert_eq!(p[1].uv[3][0], [11.5, 1.0]);
        // The others are the same texture flipped into place.
        assert_eq!(p[2].uv[0][0], [1.0, 0.0]);
        assert_eq!(p[3].uv[3][0], [0.0, 0.0]);
        assert_eq!(p[4].uv[2][0], [0.0, 0.0]);
        assert!(p[1..].iter().all(|q| q.material == 0));
        assert!(p.iter().skip(1).all(|q| q.colors == [Rgba::WHITE; 4]));
    }

    #[test]
    fn four_frames_use_their_own_textures() {
        let p = run(&window(4, 0));
        assert_eq!(p.len(), 5);
        // Left and top from frame 0 (8 × 4), right and bottom from frame 3 (11 × 7).
        assert_eq!(
            rect(&p[0]),
            [
                -50.0 + 8.0 - 1.0,
                20.0 - 4.0 + 3.0,
                100.0 - 19.0 + 3.0,
                40.0 - 11.0 + 7.0
            ]
        );
        assert_eq!(rect(&p[2]), [39.0, 20.0, 11.0, 33.0]);
        assert_eq!(p[2].uv[0][0], [0.0, 0.0]);
        assert_eq!(
            p.iter().map(|q| q.material).collect::<Vec<_>>(),
            [9, 0, 1, 3, 2]
        );
    }

    #[test]
    fn eight_frames() {
        let p = run(&window(8, 0));
        assert_eq!(p.len(), 9);
        assert_eq!(
            p.iter().map(|q| q.material).collect::<Vec<_>>(),
            [9, 0, 6, 1, 4, 5, 2, 7, 3]
        );
        // The top edge stretches between the corners.
        assert_eq!(rect(&p[2]), [-42.0, 20.0, 81.0, 4.0]);
        assert_eq!(p[2].uv[3][0], [1.0, 1.0]);
    }

    #[test]
    fn flips_and_one_material() {
        let mut win = window(8, 1);
        win.frames[0].flip = FLIP_H;
        let p = run(&win);
        assert!(p.iter().all(|q| q.material == 9));
        assert_eq!(p[1].uv[0][0], [1.0, 0.0]);
        let c = Corners::new(0.0, 0.0, 1.0, 0.5);
        assert_eq!(c.flip(ROTATE_90).0[0], [0.0, 1.0]);
        assert_eq!(c.flip(ROTATE_270).0[1], [1.0, 1.0]);
        assert_eq!(c.flip(FLIP_V).0[3], [1.0, 0.5]);
    }

    #[test]
    fn frames_can_spread_content_colours() {
        let p = run(&window(1, 2));
        // The top left piece starts at the window's top left corner and spans to the right frame.
        assert_eq!(p[1].colors[0], Rgba::new(0, 0, 0, 255));
        assert_eq!(p[1].colors[1], Rgba::new(235, 0, 0, 255));
    }

    #[test]
    fn odd_frame_counts_use_one() {
        assert_eq!(run(&window(3, 0)).len(), 5);
    }
}
