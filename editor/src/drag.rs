//! Moving and resizing the selected pane on the picture.

use eframe::egui::{CursorIcon, Pos2, Vec2 as Size};
use lytkit_format::Vec2;
use lytkit_format::layout::Pane;
use lytkit_session::{Frame, Grip};

/// Edges and corners that can be dragged: -1 is left or top, and 1 is right or bottom.
const EDGES: [[i8; 2]; 8] = [
    [-1, -1],
    [1, -1],
    [1, 1],
    [-1, 1],
    [0, -1],
    [1, 0],
    [0, 1],
    [-1, 0],
];
/// How far from a handle a press still takes it.
const REACH: f32 = 7.0;

/// A handle of the selected pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Handle {
    pub(crate) edge: [i8; 2],
    pub(crate) at: Pos2,
    pub(crate) cursor: CursorIcon,
}

/// The handles of a pane with these corners in the window. A small side has none in its middle.
pub(crate) fn handles(corners: [Pos2; 4]) -> Vec<Handle> {
    let [a, b, c, d] = corners;
    let center = a + ((c - a) + (b - a) + (d - a)) / 4.0;
    let width = a.distance(b);
    let height = a.distance(d);
    let mut out = Vec::new();
    for edge in EDGES {
        let small = (edge[0] == 0 && width < REACH * 4.0) || (edge[1] == 0 && height < REACH * 4.0);
        if small {
            continue;
        }
        let part = |v: i8| (f32::from(v) + 1.0) / 2.0;
        let at = a + (b - a) * part(edge[0]) + (d - a) * part(edge[1]);
        out.push(Handle {
            edge,
            at,
            cursor: cursor(at - center),
        });
    }
    out
}

/// The handle at a place in the window.
pub(crate) fn handle_at(handles: &[Handle], pointer: Pos2) -> Option<Handle> {
    let near = |h: &&Handle| h.at.distance(pointer) <= REACH;
    handles.iter().find(near).copied()
}

fn cursor(direction: Size) -> CursorIcon {
    let eighth = (direction.angle() / std::f32::consts::FRAC_PI_4).round() as i32;
    match eighth.rem_euclid(4) {
        0 => CursorIcon::ResizeHorizontal,
        1 => CursorIcon::ResizeNwSe,
        2 => CursorIcon::ResizeVertical,
        _ => CursorIcon::ResizeNeSw,
    }
}

/// A pane that follows the pointer.
#[derive(Debug, Clone)]
pub(crate) struct Drag {
    start: Pane,
    grip: Grip,
    // The pixel of the picture where the drag began.
    from: [f32; 2],
    edge: Option<[i8; 2]>,
}

impl Drag {
    pub(crate) fn new(
        frame: &Frame,
        start: Pane,
        from: [f32; 2],
        edge: Option<[i8; 2]>,
    ) -> Option<Drag> {
        let index = frame.panes.iter().position(|p| start.name == p.name())?;
        Some(Drag {
            grip: frame.grip(index)?,
            start,
            from,
            edge,
        })
    }

    pub(crate) fn label(&self) -> &'static str {
        if self.edge.is_some() {
            "Size"
        } else {
            "Position"
        }
    }

    /// The pane for a pointer at `to`. `free` allows parts of a unit, and `straight` moves along one axis.
    pub(crate) fn pane(&self, to: [f32; 2], free: bool, straight: bool) -> Option<Pane> {
        let mut by = [to[0] - self.from[0], to[1] - self.from[1]];
        let mut pane = self.start.clone();
        let shift = if let Some(edge) = self.edge {
            let (shift, size) = self.grip.resize_by(pane.size, edge, by, !free)?;
            pane.size = size;
            shift
        } else {
            if straight {
                by[usize::from(by[0].abs() >= by[1].abs())] = 0.0;
            }
            let Vec2 { x, y } = self.grip.move_by(by);
            if free {
                Vec2::new(x, y)
            } else {
                Vec2::new(x.round(), y.round())
            }
        };
        pane.translate.x += shift.x;
        pane.translate.y += shift.y;
        Some(pane)
    }
}

/// The pane after a move by some pixels, for the arrow keys.
pub(crate) fn nudge(frame: &Frame, mut pane: Pane, by: [f32; 2]) -> Option<Pane> {
    let index = frame.panes.iter().position(|p| pane.name == p.name())?;
    let shift = frame.grip(index)?.move_by(by);
    let tidy = |v: f32| (v * 1000.0).round() / 1000.0;
    pane.translate.x = tidy(pane.translate.x + shift.x);
    pane.translate.y = tidy(pane.translate.y + shift.y);
    Some(pane)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn small_sides_have_no_middle_handles() {
        let square = |w: f32, h: f32| [pos2(0., 0.), pos2(w, 0.), pos2(w, h), pos2(0., h)];
        assert_eq!(handles(square(100.0, 100.0)).len(), 8);
        assert_eq!(handles(square(100.0, 10.0)).len(), 6);
        assert_eq!(handles(square(10.0, 10.0)).len(), 4);
    }

    #[test]
    fn cursors_follow_the_turn_of_the_pane() {
        let at = |edge: [i8; 2], corners| {
            let handles = handles(corners);
            handles.iter().find(|h| h.edge == edge).unwrap().cursor
        };
        let flat = [pos2(0., 0.), pos2(99., 0.), pos2(99., 99.), pos2(0., 99.)];
        assert_eq!(at([1, 0], flat), CursorIcon::ResizeHorizontal);
        assert_eq!(at([0, -1], flat), CursorIcon::ResizeVertical);
        assert_eq!(at([1, 1], flat), CursorIcon::ResizeNwSe);
        assert_eq!(at([1, -1], flat), CursorIcon::ResizeNeSw);
        let turned = [pos2(99., 0.), pos2(99., 99.), pos2(0., 99.), pos2(0., 0.)];
        assert_eq!(at([1, 0], turned), CursorIcon::ResizeVertical);
    }
}
