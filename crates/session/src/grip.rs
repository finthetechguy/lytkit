//! Moving and resizing a pane by pixels of the picture.

use lytkit_format::Vec2;
use lytkit_runtime::{Horizontal, Mtx34, Vertical};

use crate::Frame;

/// The part of a matrix that turns and scales.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Linear([f32; 4]);

impl Linear {
    const IDENTITY: Linear = Linear([1.0, 0.0, 0.0, 1.0]);

    fn of(matrix: &Mtx34) -> Linear {
        let zero = matrix.transform_2d(Vec2::default());
        let x = matrix.transform_2d(Vec2::new(1.0, 0.0));
        let y = matrix.transform_2d(Vec2::new(0.0, 1.0));
        Linear([x.x - zero.x, y.x - zero.x, x.y - zero.y, y.y - zero.y])
    }

    fn apply(self, v: Vec2) -> Vec2 {
        let [a, b, c, d] = self.0;
        Vec2::new(a * v.x + b * v.y, c * v.x + d * v.y)
    }

    fn inverse(self) -> Option<Linear> {
        let [a, b, c, d] = self.0;
        let det = a * d - b * c;
        let inverse = Linear([d / det, -b / det, -c / det, a / det]);
        (det.abs() > 1e-6 && inverse.0.iter().all(|v| v.is_finite())).then_some(inverse)
    }
}

/// How a pane follows the pointer. It stays right while the pane is moved or resized.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grip {
    to_parent: Linear,
    from_pane: Linear,
    to_pane: Option<Linear>,
    // Where the origin is in the pane, from 0 at the left and top to 1 at the right and bottom.
    origin: Vec2,
}

impl Frame {
    /// A grip on a pane, or `None` if its parent is flat, so that no movement would be seen.
    pub fn grip(&self, pane: usize) -> Option<Grip> {
        let pane = self.panes.get(pane)?;
        let parent = pane.parent().and_then(|p| self.panes.get(p));
        let parent = parent.map_or(Linear::IDENTITY, |p| Linear::of(p.global_matrix()));
        let from_pane = Linear::of(pane.global_matrix());
        Some(Grip {
            to_parent: parent.inverse()?,
            from_pane,
            to_pane: from_pane.inverse(),
            origin: Vec2::new(
                match pane.origin_x() {
                    Horizontal::Left => 0.0,
                    Horizontal::Center => 0.5,
                    Horizontal::Right => 1.0,
                },
                match pane.origin_y() {
                    Vertical::Top => 0.0,
                    Vertical::Center => 0.5,
                    Vertical::Bottom => 1.0,
                },
            ),
        })
    }
}

impl Grip {
    /// The change of the position that moves the pane by some pixels to the right and down.
    pub fn move_by(&self, [x, y]: [f32; 2]) -> Vec2 {
        self.to_parent.apply(Vec2::new(x, -y))
    }

    /// The change of the position, and the new size, when an edge or a corner is dragged by some pixels.
    ///
    /// `edge` is -1 for the left or top edge, 1 for the right or bottom edge, and 0 for neither, along
    /// each axis. The other edges stay where they are. `whole` changes the size in whole units.
    pub fn resize_by(
        &self,
        size: Vec2,
        edge: [i8; 2],
        [x, y]: [f32; 2],
        whole: bool,
    ) -> Option<(Vec2, Vec2)> {
        let by = self.to_pane?.apply(Vec2::new(x, -y));
        let grow = |size: f32, edge: i8, by: f32| {
            let by = f32::from(edge) * by;
            let by = if whole { by.round() } else { by };
            (size + by).max(0.0) - size
        };
        let grown = Vec2::new(grow(size.x, edge[0], by.x), grow(size.y, edge[1], -by.y));
        let shift = |edge: i8, origin: f32, grown: f32| match edge {
            -1 => (origin - 1.0) * grown,
            _ => origin * grown,
        };
        let shift = Vec2::new(
            shift(edge[0], self.origin.x, grown.x),
            -shift(edge[1], self.origin.y, grown.y),
        );
        let shift = self.to_parent.apply(self.from_pane.apply(shift));
        Some((shift, Vec2::new(size.x + grown.x, size.y + grown.y)))
    }
}
