//! Matrices for panes and textures.
//!
//! Float operations keep a fixed order, so results are the same on every target.

use lytkit_format::{Vec2, Vec3};

const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;

/// An affine 3D transform with column vectors: `p' = m * p`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mtx34 {
    /// Rows; the last column is the translation.
    pub m: [[f32; 4]; 3],
}

impl Default for Mtx34 {
    fn default() -> Self {
        Mtx34::IDENTITY
    }
}

impl Mtx34 {
    /// The identity.
    pub const IDENTITY: Mtx34 = Mtx34 {
        m: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
        ],
    };

    /// A translation.
    pub fn translate(t: Vec3) -> Mtx34 {
        let mut r = Mtx34::IDENTITY;
        r.m[0][3] = t.x;
        r.m[1][3] = t.y;
        r.m[2][3] = t.z;
        r
    }

    /// A pane transform: scale, then rotate about X, Y and Z in degrees, then translate.
    pub fn srt(translate: Vec3, rotate: Vec3, scale: Vec2) -> Mtx34 {
        let mut m = Mtx34::IDENTITY;
        m.m[0][0] = scale.x;
        m.m[1][1] = scale.y;
        if rotate.x != 0.0 {
            m = rotation(rotate.x, 1, 2).mul(&m);
        }
        if rotate.y != 0.0 {
            m = rotation(-rotate.y, 0, 2).mul(&m);
        }
        if rotate.z != 0.0 {
            m = rotation(rotate.z, 0, 1).mul(&m);
        }
        m.m[0][3] += translate.x;
        m.m[1][3] += translate.y;
        m.m[2][3] += translate.z;
        m
    }

    /// `self * other`.
    pub fn mul(&self, other: &Mtx34) -> Mtx34 {
        let (a, b) = (&self.m, &other.m);
        let mut r = Mtx34::IDENTITY;
        for i in 0..3 {
            for j in 0..4 {
                let mut v = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
                if j == 3 {
                    v += a[i][3];
                }
                r.m[i][j] = v;
            }
        }
        r
    }

    /// The point on the layout plane that `p` moves to; z is dropped.
    pub fn transform_2d(&self, p: Vec2) -> Vec2 {
        let m = &self.m;
        Vec2::new(
            m[0][0] * p.x + m[0][1] * p.y + m[0][3],
            m[1][0] * p.x + m[1][1] * p.y + m[1][3],
        )
    }

    /// The inverse, or `None` if the matrix cannot be inverted, such as with a zero scale.
    pub fn inverse(&self) -> Option<Mtx34> {
        let m = &self.m;
        let c00 = m[1][1] * m[2][2] - m[1][2] * m[2][1];
        let c01 = m[1][2] * m[2][0] - m[1][0] * m[2][2];
        let c02 = m[1][0] * m[2][1] - m[1][1] * m[2][0];
        let det = m[0][0] * c00 + m[0][1] * c01 + m[0][2] * c02;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let inv = 1.0 / det;
        let mut r = [[0.0; 4]; 3];
        r[0][0] = c00 * inv;
        r[0][1] = (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * inv;
        r[0][2] = (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * inv;
        r[1][0] = c01 * inv;
        r[1][1] = (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * inv;
        r[1][2] = (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * inv;
        r[2][0] = c02 * inv;
        r[2][1] = (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * inv;
        r[2][2] = (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * inv;
        for row in &mut r {
            row[3] = -(row[0] * m[0][3] + row[1] * m[1][3] + row[2] * m[2][3]);
        }
        Some(Mtx34 { m: r })
    }
}

/// A rotation by `deg` in the plane of axes `a` and `b`, turning `a` towards `b`.
fn rotation(deg: f32, a: usize, b: usize) -> Mtx34 {
    let (s, c) = sin_cos(deg);
    let mut r = Mtx34::IDENTITY;
    r.m[a][a] = c;
    r.m[a][b] = -s;
    r.m[b][a] = s;
    r.m[b][b] = c;
    r
}

/// Sine and cosine of an angle in degrees.
pub fn sin_cos(deg: f32) -> (f32, f32) {
    let rad = deg * DEG_TO_RAD;
    (libm::sinf(rad), libm::cosf(rad))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec2, b: Vec2) -> bool {
        (a.x - b.x).abs() < 1e-4 && (a.y - b.y).abs() < 1e-4
    }

    #[test]
    fn srt_order() {
        let m = Mtx34::srt(
            Vec3::new(10.0, 20.0, 3.0),
            Vec3::new(0.0, 0.0, 90.0),
            Vec2::new(2.0, 1.0),
        );
        // Scale x by 2, turn (2, 0) to (0, 2), then move.
        assert!(close(
            m.transform_2d(Vec2::new(1.0, 0.0)),
            Vec2::new(10.0, 22.0)
        ));
        assert_eq!(m.m[2][3], 3.0);
    }

    #[test]
    fn rotations_follow_the_right_hand_rule() {
        let x = Mtx34::srt(
            Vec3::default(),
            Vec3::new(90.0, 0.0, 0.0),
            Vec2::new(1.0, 1.0),
        );
        // A point on +y turns to +z.
        assert!((x.m[2][1] - 1.0).abs() < 1e-6);
        let y = Mtx34::srt(
            Vec3::default(),
            Vec3::new(0.0, 90.0, 0.0),
            Vec2::new(1.0, 1.0),
        );
        // A point on +x turns to -z.
        assert!((y.m[2][0] + 1.0).abs() < 1e-6);
        assert!((y.m[0][2] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn identity_rotation_is_exact() {
        let m = Mtx34::srt(
            Vec3::new(1.5, -2.5, 0.0),
            Vec3::default(),
            Vec2::new(3.0, 4.0),
        );
        assert_eq!(m.m[0], [3.0, 0.0, 0.0, 1.5]);
        assert_eq!(m.m[1], [0.0, 4.0, 0.0, -2.5]);
    }

    #[test]
    fn inverse() {
        let m = Mtx34::srt(
            Vec3::new(5.0, -7.0, 1.0),
            Vec3::new(0.0, 0.0, 30.0),
            Vec2::new(2.0, 0.5),
        );
        let p = Vec2::new(3.0, 4.0);
        let back = m.inverse().unwrap().transform_2d(m.transform_2d(p));
        assert!(close(back, p));
        let m = Mtx34::srt(
            Vec3::new(5.0, -7.0, 1.0),
            Vec3::new(10.0, 20.0, 30.0),
            Vec2::new(2.0, 0.5),
        );
        let id = m.mul(&m.inverse().unwrap());
        for (row, want) in id.m.iter().zip(Mtx34::IDENTITY.m) {
            for (v, w) in row.iter().zip(want) {
                assert!((v - w).abs() < 1e-5);
            }
        }
        let flat = Mtx34::srt(Vec3::default(), Vec3::default(), Vec2::new(0.0, 1.0));
        assert!(flat.inverse().is_none());
    }
}
