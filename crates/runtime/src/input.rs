//! One frame of touch and key input, supplied by the host.

use core::ops::{BitOr, BitOrAssign};

/// A set of keys. The bits are the ones the console's input service uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct Keys(pub u32);

impl Keys {
    /// No keys.
    pub const NONE: Keys = Keys(0);
    /// The A button.
    pub const A: Keys = Keys(1 << 0);
    /// The B button.
    pub const B: Keys = Keys(1 << 1);
    /// Select.
    pub const SELECT: Keys = Keys(1 << 2);
    /// Start.
    pub const START: Keys = Keys(1 << 3);
    /// Right on the D-pad.
    pub const DPAD_RIGHT: Keys = Keys(1 << 4);
    /// Left on the D-pad.
    pub const DPAD_LEFT: Keys = Keys(1 << 5);
    /// Up on the D-pad.
    pub const DPAD_UP: Keys = Keys(1 << 6);
    /// Down on the D-pad.
    pub const DPAD_DOWN: Keys = Keys(1 << 7);
    /// The R button.
    pub const R: Keys = Keys(1 << 8);
    /// The L button.
    pub const L: Keys = Keys(1 << 9);
    /// The X button.
    pub const X: Keys = Keys(1 << 10);
    /// The Y button.
    pub const Y: Keys = Keys(1 << 11);
    /// The ZL button.
    pub const ZL: Keys = Keys(1 << 14);
    /// The ZR button.
    pub const ZR: Keys = Keys(1 << 15);
    /// Right on the Circle Pad.
    pub const CIRCLE_RIGHT: Keys = Keys(1 << 28);
    /// Left on the Circle Pad.
    pub const CIRCLE_LEFT: Keys = Keys(1 << 29);
    /// Up on the Circle Pad.
    pub const CIRCLE_UP: Keys = Keys(1 << 30);
    /// Down on the Circle Pad.
    pub const CIRCLE_DOWN: Keys = Keys(1 << 31);

    /// True if the two sets share a key.
    pub const fn intersects(self, other: Keys) -> bool {
        self.0 & other.0 != 0
    }
}

impl BitOr for Keys {
    type Output = Keys;

    fn bitor(self, other: Keys) -> Keys {
        Keys(self.0 | other.0)
    }
}

impl BitOrAssign for Keys {
    fn bitor_assign(&mut self, other: Keys) {
        self.0 |= other.0;
    }
}

/// One frame of input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InputState {
    /// Keys that went down this frame.
    pub pressed: Keys,
    /// Keys that are down.
    pub held: Keys,
    /// The touched pixel of the 320×240 bottom screen, from its top left corner, or `None`.
    pub touch: Option<(i32, i32)>,
}

impl InputState {
    /// A touch at a pixel of the bottom screen.
    pub fn touch(x: i32, y: i32) -> InputState {
        InputState {
            touch: Some((x, y)),
            ..InputState::default()
        }
    }

    /// Keys that went down this frame.
    pub fn press(keys: Keys) -> InputState {
        InputState {
            pressed: keys,
            held: keys,
            touch: None,
        }
    }
}
