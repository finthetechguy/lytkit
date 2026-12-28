//! Scan conversion of triangles and quads.
//!
//! A quad is split into the triangles (top left, top right, bottom right) and (top left, bottom right,
//! bottom left). Pixels are sampled at their centres with a top-left fill rule, so shapes that share an
//! edge never cover a pixel twice or leave a gap. Colours and texture coordinates are interpolated
//! linearly, and there is no anti-aliasing.

use crate::target::Target;

/// A corner of a triangle in pixel space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    /// Position in pixels, with y going down.
    pub pos: [f32; 2],
    /// Colour, each channel from 0 to 255.
    pub color: [f32; 4],
    /// The three texture coordinate sets.
    pub uv: [[f32; 2]; 3],
}

/// How a texture coordinate set changes from one pixel to the next.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Gradient {
    /// Change of u along x.
    pub du_dx: f32,
    /// Change of v along x.
    pub dv_dx: f32,
    /// Change of u along y.
    pub du_dy: f32,
    /// Change of v along y.
    pub dv_dy: f32,
}

/// One pixel that a triangle covers.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Fragment {
    /// Column.
    pub x: usize,
    /// Row.
    pub y: usize,
    /// The interpolated colour, rounded.
    pub color: [u8; 4],
    /// The interpolated texture coordinate sets.
    pub uv: [[f32; 2]; 3],
    /// How each texture coordinate set changes across the triangle.
    pub gradients: [Gradient; 3],
}

/// How interpolated values are rounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorRounding {
    /// To the nearest value, as emulators do.
    #[default]
    Nearest,
    /// Down, as the console does. Shades between vertex colours come out up to one level darker, and
    /// linear filtering reads 2/256 of a texel lower along S and T.
    Truncate,
}

/// Colours the pixels that a triangle covers.
pub trait Shader {
    /// The new value of a pixel whose current value is `dst`, or `None` to leave it.
    fn shade(&self, frag: &Fragment, dst: [u8; 4]) -> Option<[u8; 4]>;

    /// How the fragment colour is rounded before [`Shader::shade`] sees it.
    fn color_rounding(&self) -> ColorRounding {
        ColorRounding::Nearest
    }
}

/// Draws a quad given as top left, top right, bottom right and bottom left corners.
pub fn draw_quad<S: Shader + ?Sized>(target: &mut Target, shader: &S, quad: &[Vertex; 4]) {
    let [tl, tr, br, bl] = quad;
    draw_triangle(target, shader, tl, tr, br);
    draw_triangle(target, shader, tl, br, bl);
}

/// Draws one triangle.
pub fn draw_triangle<S: Shader + ?Sized>(
    target: &mut Target,
    shader: &S,
    v0: &Vertex,
    v1: &Vertex,
    v2: &Vertex,
) {
    let mut area = edge(v0.pos, v1.pos, v2.pos);
    if !area.is_finite() || area.abs() <= 1e-8 {
        return;
    }
    let (v0, mut v1, mut v2) = (v0, v1, v2);
    if area < 0.0 {
        core::mem::swap(&mut v1, &mut v2);
        area = -area;
    }
    let (p0, p1, p2) = (v0.pos, v1.pos, v2.pos);
    let (w, h) = (target.width(), target.height());
    if w == 0 || h == 0 {
        return;
    }
    let min_x = libm::floorf(p0[0].min(p1[0]).min(p2[0])).max(0.0);
    let max_x = libm::ceilf(p0[0].max(p1[0]).max(p2[0])).min(w as f32 - 1.0);
    let min_y = libm::floorf(p0[1].min(p1[1]).min(p2[1])).max(0.0);
    let max_y = libm::ceilf(p0[1].max(p1[1]).max(p2[1])).min(h as f32 - 1.0);
    if min_x > max_x || min_y > max_y {
        return;
    }
    let (min_x, max_x) = (min_x as usize, max_x as usize);
    let (min_y, max_y) = (min_y as usize, max_y as usize);

    let gradients = [0, 1, 2].map(|set| gradient(v0, v1, v2, set));
    let inv_area = 1.0 / area;
    // Evaluate a shared edge in the same direction on both sides so rounding cannot open a seam.
    let edges = [(p1, p2), (p2, p0), (p0, p1)].map(|(a, b)| {
        if is_top_left(a, b) {
            (a, b, true)
        } else {
            (b, a, false)
        }
    });

    let rounding = shader.color_rounding();
    for y in min_y..=max_y {
        let py = y as f32 + 0.5;
        for x in min_x..=max_x {
            let p = [x as f32 + 0.5, py];
            if edges
                .iter()
                .any(|&(a, b, inclusive)| (edge(a, b, p) >= 0.0) != inclusive)
            {
                continue;
            }
            let w0 = edge(p1, p2, p) * inv_area;
            let w1 = edge(p2, p0, p) * inv_area;
            let w2 = 1.0 - w0 - w1;
            let lerp = |a: f32, b: f32, c: f32| a * w0 + b * w1 + c * w2;
            let color = [0, 1, 2, 3]
                .map(|c| color_byte(lerp(v0.color[c], v1.color[c], v2.color[c]), rounding));
            let uv = [0, 1, 2].map(|s| {
                [
                    lerp(v0.uv[s][0], v1.uv[s][0], v2.uv[s][0]),
                    lerp(v0.uv[s][1], v1.uv[s][1], v2.uv[s][1]),
                ]
            });
            let frag = Fragment {
                x,
                y,
                color,
                uv,
                gradients,
            };
            let i = (y * w + x) * 4;
            let px = &mut target.pixels_mut()[i..i + 4];
            let dst = [px[0], px[1], px[2], px[3]];
            if let Some(out) = shader.shade(&frag, dst) {
                px.copy_from_slice(&out);
            }
        }
    }
}

/// Twice the signed area of the triangle `a`, `b`, `p`; positive when it turns clockwise on screen.
fn edge(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

// With y going down, a top edge runs towards +x and a left edge runs upwards.
fn is_top_left(a: [f32; 2], b: [f32; 2]) -> bool {
    (a[1] == b[1] && b[0] > a[0]) || b[1] < a[1]
}

fn gradient(v0: &Vertex, v1: &Vertex, v2: &Vertex, set: usize) -> Gradient {
    let e1 = [v1.pos[0] - v0.pos[0], v1.pos[1] - v0.pos[1]];
    let e2 = [v2.pos[0] - v0.pos[0], v2.pos[1] - v0.pos[1]];
    let d1 = [v1.uv[set][0] - v0.uv[set][0], v1.uv[set][1] - v0.uv[set][1]];
    let d2 = [v2.uv[set][0] - v0.uv[set][0], v2.uv[set][1] - v0.uv[set][1]];
    let det = e1[0] * e2[1] - e1[1] * e2[0];
    if det.abs() < 1e-12 {
        return Gradient::default();
    }
    Gradient {
        du_dx: (d1[0] * e2[1] - d2[0] * e1[1]) / det,
        dv_dx: (d1[1] * e2[1] - d2[1] * e1[1]) / det,
        du_dy: (d2[0] * e1[0] - d1[0] * e2[0]) / det,
        dv_dy: (d2[1] * e1[0] - d1[1] * e2[0]) / det,
    }
}

/// Rounds a 0 to 255 value to a byte, clamping values outside the range.
fn color_byte(v: f32, rounding: ColorRounding) -> u8 {
    match rounding {
        ColorRounding::Nearest => to_u8(v),
        // The small allowance keeps a colour that is the same at every vertex exact despite float error.
        ColorRounding::Truncate => to_u8(v - 0.5 + 1.0 / 1024.0),
    }
}

pub(crate) fn to_u8(v: f32) -> u8 {
    if v.is_nan() || v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        (v + 0.5) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::fnv1a;

    struct Flat;

    impl Shader for Flat {
        fn shade(&self, frag: &Fragment, _dst: [u8; 4]) -> Option<[u8; 4]> {
            Some(frag.color)
        }
    }

    struct Rounded(ColorRounding);

    impl Shader for Rounded {
        fn shade(&self, frag: &Fragment, _dst: [u8; 4]) -> Option<[u8; 4]> {
            Some(frag.color)
        }

        fn color_rounding(&self) -> ColorRounding {
            self.0
        }
    }

    #[test]
    fn truncated_colours_round_down_but_keep_constants() {
        let draw = |rounding, colors: [[f32; 4]; 4]| {
            let mut t = Target::new(64, 4);
            draw_quad(
                &mut t,
                &Rounded(rounding),
                &rect(0.0, 0.0, 64.0, 4.0, colors),
            );
            t
        };
        let flat = [[255.0, 128.0, 3.0, 255.0]; 4];
        assert_eq!(
            draw(ColorRounding::Truncate, flat).pixels(),
            draw(ColorRounding::Nearest, flat).pixels()
        );

        let black = [0.0, 0.0, 0.0, 255.0];
        let white = [255.0, 255.0, 255.0, 255.0];
        let ramp = [black, white, white, black];
        let (near, trunc) = (
            draw(ColorRounding::Nearest, ramp),
            draw(ColorRounding::Truncate, ramp),
        );
        let (mut lower, mut same) = (0, 0);
        for x in 0..64 {
            let (n, t) = (near.pixel(x, 1)[0], trunc.pixel(x, 1)[0]);
            assert!(t == n || t + 1 == n, "x {x}: {t} vs {n}");
            if t < n {
                lower += 1;
            } else {
                same += 1;
            }
        }
        assert!(lower > 0 && same > 0, "{lower} lower, {same} same");
    }

    struct Count;

    impl Shader for Count {
        fn shade(&self, _frag: &Fragment, dst: [u8; 4]) -> Option<[u8; 4]> {
            Some([dst[0] + 1, 0, 0, 255])
        }
    }

    fn v(x: f32, y: f32, color: [f32; 4]) -> Vertex {
        Vertex {
            pos: [x, y],
            color,
            uv: [[x / 64.0, y / 64.0]; 3],
        }
    }

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32, c: [[f32; 4]; 4]) -> [Vertex; 4] {
        [
            v(x0, y0, c[0]),
            v(x1, y0, c[1]),
            v(x1, y1, c[2]),
            v(x0, y1, c[3]),
        ]
    }

    const WHITE: [f32; 4] = [255.0; 4];

    #[test]
    fn whole_pixel_rect_covers_exactly() {
        let mut t = Target::new(32, 32);
        draw_quad(&mut t, &Count, &rect(10.0, 10.0, 20.0, 15.0, [WHITE; 4]));
        let hits: usize = t.pixels().chunks(4).map(|p| usize::from(p[0])).sum();
        assert_eq!(hits, 50);
        assert_eq!(t.pixel(10, 10)[0], 1);
        assert_eq!(t.pixel(19, 14)[0], 1);
        assert_eq!(t.pixel(20, 14)[0], 0);
        assert_eq!(t.pixel(19, 15)[0], 0);
    }

    #[test]
    fn shared_edges_have_no_gaps_or_overlaps() {
        let mut t = Target::new(64, 64);
        let (a, b, c) = (3.3, 31.7, 60.2);
        let quads = [
            rect(a, a, b, b, [WHITE; 4]),
            rect(b, a, c, b, [WHITE; 4]),
            rect(a, b, b, c, [WHITE; 4]),
            rect(b, b, c, c, [WHITE; 4]),
        ];
        for q in &quads {
            draw_quad(&mut t, &Count, q);
        }
        for y in 0..64 {
            for x in 0..64 {
                let inside = (3..60).contains(&x) && (3..60).contains(&y);
                assert_eq!(t.pixel(x, y)[0], u8::from(inside), "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn fractional_diagonal_has_single_coverage() {
        let mut t = Target::new(32, 32);
        let q = rect(0.56, 0.3, 30.44, 30.7, [WHITE; 4]);
        draw_quad(&mut t, &Count, &q);
        for y in 0..31 {
            for x in 1..30 {
                assert_eq!(t.pixel(x, y)[0], 1, "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn splits_along_the_top_left_diagonal() {
        let mut t = Target::new(16, 16);
        let black = [0.0, 0.0, 0.0, 255.0];
        let red = [255.0, 0.0, 0.0, 255.0];
        draw_quad(
            &mut t,
            &Flat,
            &rect(0.0, 0.0, 16.0, 16.0, [black, red, black, black]),
        );
        // Below the top-left to bottom-right diagonal only the bottom corners count.
        assert_eq!(t.pixel(2, 13)[0], 0);
        assert!(t.pixel(13, 2)[0] > 150);
    }

    #[test]
    fn degenerate_and_offscreen_draw_nothing() {
        let mut t = Target::new(8, 8);
        let flat = v(1.0, 1.0, WHITE);
        draw_triangle(
            &mut t,
            &Count,
            &flat,
            &v(5.0, 5.0, WHITE),
            &v(3.0, 3.0, WHITE),
        );
        draw_quad(&mut t, &Count, &rect(20.0, 20.0, 30.0, 30.0, [WHITE; 4]));
        draw_quad(&mut t, &Count, &rect(f32::NAN, 0.0, 4.0, 4.0, [WHITE; 4]));
        assert!(t.pixels().iter().all(|&b| b == 0));
    }

    #[test]
    fn winding_does_not_matter() {
        let mut a = Target::new(16, 16);
        let mut b = Target::new(16, 16);
        let (p, q, r) = (v(1.0, 1.0, WHITE), v(14.0, 3.0, WHITE), v(5.0, 14.5, WHITE));
        draw_triangle(&mut a, &Count, &p, &q, &r);
        draw_triangle(&mut b, &Count, &p, &r, &q);
        assert_eq!(a, b);
    }

    #[test]
    fn gradients_follow_the_coordinates() {
        struct Check;
        impl Shader for Check {
            fn shade(&self, frag: &Fragment, _dst: [u8; 4]) -> Option<[u8; 4]> {
                let g = frag.gradients[0];
                assert!((g.du_dx - 1.0 / 64.0).abs() < 1e-6);
                assert!((g.dv_dy - 1.0 / 64.0).abs() < 1e-6);
                assert!(g.dv_dx.abs() < 1e-6 && g.du_dy.abs() < 1e-6);
                None
            }
        }
        let mut t = Target::new(16, 16);
        draw_quad(&mut t, &Check, &rect(0.0, 0.0, 16.0, 16.0, [WHITE; 4]));
    }

    #[test]
    fn gradient_quad_hash() {
        let mut t = Target::new(64, 48);
        let c = [
            [255.0, 0.0, 0.0, 255.0],
            [0.0, 255.0, 0.0, 255.0],
            [0.0, 0.0, 255.0, 128.0],
            [255.0, 255.0, 255.0, 0.0],
        ];
        draw_quad(&mut t, &Flat, &rect(4.25, 3.5, 59.75, 44.0, c));
        assert_eq!(fnv1a(t.pixels()), GRADIENT_QUAD);
    }

    #[test]
    fn rotated_quad_hash() {
        let mut t = Target::new(64, 64);
        let (s, c) = (libm::sinf(0.4), libm::cosf(0.4));
        let corner = |x: f32, y: f32| [32.0 + x * c - y * s, 32.0 + x * s + y * c];
        let p = [
            corner(-20.0, -12.0),
            corner(20.0, -12.0),
            corner(20.0, 12.0),
            corner(-20.0, 12.0),
        ];
        let colors = [
            [255.0, 128.0, 0.0, 255.0],
            [0.0, 128.0, 255.0, 255.0],
            [64.0, 64.0, 64.0, 255.0],
            [255.0, 255.0, 0.0, 255.0],
        ];
        let quad = [0, 1, 2, 3].map(|i| Vertex {
            pos: p[i],
            color: colors[i],
            uv: [[0.0; 2]; 3],
        });
        draw_quad(&mut t, &Flat, &quad);
        assert_eq!(fnv1a(t.pixels()), ROTATED_QUAD);
    }

    const GRADIENT_QUAD: u64 = 0x9274_6dfe_3c23_765e;
    const ROTATED_QUAD: u64 = 0xd585_fef1_4bfa_b9f4;
}
