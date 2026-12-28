//! The alpha test and blending into the target.
//!
//! Blending works on bytes: each term is `value · factor` on a 0 to 255² scale, and the result is
//! rounded once. Logic operations are ignored.

use lytkit_format::layout::{AlphaCompare, BlendMode, Material as MaterialFile};
use lytkit_format::{Flavor, Layout as LayoutFile};

use crate::raster::to_u8;
use crate::tev::div255;

/// Blend equations, as `mat1` numbers them.
pub mod op {
    /// No blending: the source replaces the target.
    pub const OFF: u8 = 0;
    /// `src · sf + dst · df`.
    pub const ADD: u8 = 1;
    /// `src · sf − dst · df`.
    pub const SUBTRACT: u8 = 2;
    /// `dst · df − src · sf`.
    pub const REVERSE_SUBTRACT: u8 = 3;
    /// The smaller of source and target.
    pub const MIN: u8 = 4;
    /// The larger of source and target.
    pub const MAX: u8 = 5;
}

/// Blend factors, as `mat1` numbers them since version 3 of Wii U layouts.
///
/// Older files number the colour factors in other ways, which [`BlendState::for_layout`] translates.
pub mod factor {
    /// 0.
    pub const ZERO: u8 = 0;
    /// 1.
    pub const ONE: u8 = 1;
    /// The target colour.
    pub const DST_COLOR: u8 = 2;
    /// 1 − the target colour.
    pub const ONE_MINUS_DST_COLOR: u8 = 3;
    /// The source alpha.
    pub const SRC_ALPHA: u8 = 4;
    /// 1 − the source alpha.
    pub const ONE_MINUS_SRC_ALPHA: u8 = 5;
    /// The target alpha.
    pub const DST_ALPHA: u8 = 6;
    /// 1 − the target alpha.
    pub const ONE_MINUS_DST_ALPHA: u8 = 7;
    /// The source colour.
    pub const SRC_COLOR: u8 = 8;
    /// 1 − the source colour.
    pub const ONE_MINUS_SRC_COLOR: u8 = 9;
}

/// How a material's fragments reach the target: the alpha test, then blending.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlendState {
    /// Blend equation for colour.
    pub color: BlendMode,
    /// Blend equation for alpha.
    pub alpha: BlendMode,
    /// The alpha test; `None` lets every fragment through.
    pub alpha_test: Option<AlphaCompare>,
}

impl Default for BlendState {
    fn default() -> Self {
        BlendState {
            color: BlendMode::DEFAULT,
            alpha: BlendMode::DEFAULT,
            alpha_test: None,
        }
    }
}

impl BlendState {
    /// The state of a material. Without a blend mode it uses the usual alpha blend, and without a
    /// separate alpha mode alpha blends like colour.
    pub fn new(file: &MaterialFile) -> BlendState {
        let color = file.blend.unwrap_or(BlendMode::DEFAULT);
        BlendState {
            color,
            alpha: file.blend_alpha.unwrap_or(color),
            alpha_test: file.alpha_compare,
        }
    }

    /// The state of a material in `layout`, whose console and version decide what the factors mean.
    pub fn for_layout(file: &MaterialFile, layout: &LayoutFile) -> BlendState {
        let state = BlendState::new(file);
        BlendState {
            color: translate(state.color, layout),
            alpha: translate(state.alpha, layout),
            ..state
        }
    }

    /// True if a fragment with this alpha passes the alpha test.
    pub fn passes(&self, alpha: u8) -> bool {
        let Some(test) = &self.alpha_test else {
            return true;
        };
        let r = to_u8(test.reference * 255.0);
        match test.function {
            0 => false,
            1 => alpha < r,
            2 => alpha <= r,
            3 => alpha == r,
            4 => alpha != r,
            5 => alpha >= r,
            6 => alpha > r,
            _ => true,
        }
    }

    /// The new target value after blending `src` over `dst`.
    pub fn blend(&self, src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
        if self.color == BlendMode::DEFAULT && self.alpha == BlendMode::DEFAULT {
            return alpha_blend(src, dst);
        }
        [0, 1, 2, 3].map(|c| {
            let mode = if c == 3 { &self.alpha } else { &self.color };
            channel(mode, src, dst, c)
        })
    }
}

pub(crate) fn alpha_blend(src: [u8; 4], dst: [u8; 4]) -> [u8; 4] {
    let a = u32::from(src[3]);
    [0, 1, 2, 3].map(|c| div255(u32::from(src[c]) * a + u32::from(dst[c]) * (255 - a)) as u8)
}

/// Gives the factors of an older file the numbers in [`factor`].
fn translate(mode: BlendMode, layout: &LayoutFile) -> BlendMode {
    let source_color = |f| match f {
        2 => factor::SRC_COLOR,
        3 => factor::ONE_MINUS_SRC_COLOR,
        _ => f,
    };
    let old = layout.header.version < 0x0300_0000;
    match layout.flavor() {
        // The 3DS has one table for each side.
        Flavor::Ctr => BlendMode {
            dst: source_color(mode.dst),
            ..mode
        },
        Flavor::Cafe if old => BlendMode {
            src: source_color(mode.src),
            dst: source_color(mode.dst),
            ..mode
        },
        _ => mode,
    }
}

fn channel(mode: &BlendMode, src: [u8; 4], dst: [u8; 4], c: usize) -> u8 {
    let (s, d) = (u32::from(src[c]), u32::from(dst[c]));
    let s_term = s * factor_value(mode.src, src, dst, c);
    let d_term = d * factor_value(mode.dst, src, dst, c);
    let v = match mode.op {
        op::OFF => return src[c],
        op::SUBTRACT => div255(s_term.saturating_sub(d_term)),
        op::REVERSE_SUBTRACT => div255(d_term.saturating_sub(s_term)),
        op::MIN => s.min(d),
        op::MAX => s.max(d),
        _ => div255(s_term + d_term),
    };
    v.min(255) as u8
}

fn factor_value(f: u8, src: [u8; 4], dst: [u8; 4], c: usize) -> u32 {
    let v = match f {
        factor::ZERO => 0,
        factor::DST_COLOR => dst[c],
        factor::ONE_MINUS_DST_COLOR => 255 - dst[c],
        factor::SRC_ALPHA => src[3],
        factor::ONE_MINUS_SRC_ALPHA => 255 - src[3],
        factor::DST_ALPHA => dst[3],
        factor::ONE_MINUS_DST_ALPHA => 255 - dst[3],
        factor::SRC_COLOR => src[c],
        factor::ONE_MINUS_SRC_COLOR => 255 - src[c],
        _ => 255,
    };
    u32::from(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lytkit_testkit::fixtures;

    fn mode(op: u8, src: u8, dst: u8) -> BlendMode {
        BlendMode {
            op,
            src,
            dst,
            logic_op: 0,
        }
    }

    fn state(color: BlendMode) -> BlendState {
        BlendState {
            color,
            alpha: color,
            alpha_test: None,
        }
    }

    const SRC: [u8; 4] = [200, 100, 0, 128];
    const DST: [u8; 4] = [50, 150, 255, 64];

    #[test]
    fn default_is_alpha_over() {
        let s = BlendState::default();
        assert_eq!(s.blend(SRC, DST), [125, 125, 127, 96]);
        assert_eq!(s.blend([9, 9, 9, 255], DST), [9, 9, 9, 255]);
        assert_eq!(s.blend([9, 9, 9, 0], DST), DST);
    }

    #[test]
    fn equations() {
        use factor::*;
        assert_eq!(state(mode(op::OFF, ZERO, ONE)).blend(SRC, DST), SRC);
        assert_eq!(
            state(mode(op::ADD, ONE, ONE)).blend(SRC, DST),
            [250, 250, 255, 192]
        );
        assert_eq!(
            state(mode(op::SUBTRACT, ONE, ONE)).blend(SRC, DST),
            [150, 0, 0, 64]
        );
        assert_eq!(
            state(mode(op::REVERSE_SUBTRACT, ONE, ONE)).blend(SRC, DST),
            [0, 50, 255, 0]
        );
        assert_eq!(
            state(mode(op::MIN, ZERO, ZERO)).blend(SRC, DST),
            [50, 100, 0, 64]
        );
        assert_eq!(
            state(mode(op::MAX, ZERO, ZERO)).blend(SRC, DST),
            [200, 150, 255, 128]
        );
        assert_eq!(state(mode(7, ONE, ZERO)).blend(SRC, DST), SRC);
    }

    #[test]
    fn factors() {
        use factor::*;
        let f = |src, dst| state(mode(op::ADD, src, dst)).blend(SRC, DST);
        assert_eq!(f(ZERO, ZERO), [0; 4]);
        assert_eq!(f(DST_COLOR, ZERO), [39, 59, 0, 32]);
        assert_eq!(f(ONE_MINUS_DST_COLOR, ZERO), [161, 41, 0, 96]);
        assert_eq!(f(ZERO, DST_ALPHA), [13, 38, 64, 16]);
        assert_eq!(f(ZERO, ONE_MINUS_DST_ALPHA), [37, 112, 191, 48]);
        assert_eq!(f(SRC_COLOR, ZERO), [157, 39, 0, 64]);
        assert_eq!(f(ONE_MINUS_SRC_COLOR, ZERO), [43, 61, 0, 64]);
        assert_eq!(f(ONE_MINUS_SRC_ALPHA, SRC_ALPHA), [125, 125, 128, 96]);
        assert_eq!(f(12, ZERO), SRC);
    }

    #[test]
    fn factors_of_each_console_and_version() {
        use factor::*;
        let mut file = fixtures::layout().materials()[1].clone();
        let mut factors = |layout: &LayoutFile, src, dst| {
            file.blend = Some(mode(op::ADD, src, dst));
            file.blend_alpha = file.blend;
            let state = BlendState::for_layout(&file, layout);
            assert_eq!(state.alpha, state.color);
            (state.color.src, state.color.dst)
        };
        let ctr = fixtures::layout();
        assert_eq!(factors(&ctr, 2, 2), (DST_COLOR, SRC_COLOR));
        let inverse = (ONE_MINUS_DST_COLOR, ONE_MINUS_SRC_COLOR);
        assert_eq!(factors(&ctr, 3, 3), inverse);
        let old = fixtures::cafe_layout(0x0202_0000);
        assert_eq!(factors(&old, 2, 2), (SRC_COLOR, SRC_COLOR));
        let inverse = (ONE_MINUS_SRC_COLOR, ONE_MINUS_SRC_COLOR);
        assert_eq!(factors(&old, 3, 3), inverse);
        let new = fixtures::cafe_layout(0x0502_0000);
        for f in 0..10 {
            assert_eq!(factors(&new, f, f), (f, f));
            if f != 2 && f != 3 {
                assert_eq!(factors(&ctr, f, f), (f, f));
                assert_eq!(factors(&old, f, f), (f, f));
            }
        }
    }

    #[test]
    fn a_white_shadow_changes_nothing() {
        let layout = fixtures::layout();
        let mut file = layout.materials()[1].clone();
        file.blend = Some(mode(op::ADD, 0, 2));
        file.blend_alpha = None;
        let state = BlendState::for_layout(&file, &layout);
        assert_eq!(state.blend([255; 4], DST), DST);
        assert_eq!(state.blend([128, 128, 128, 255], DST), [25, 75, 128, 64]);
    }

    #[test]
    fn separate_alpha_equation() {
        let s = BlendState {
            color: mode(op::OFF, 0, 0),
            alpha: mode(op::ADD, factor::ZERO, factor::ONE),
            alpha_test: None,
        };
        assert_eq!(s.blend(SRC, DST), [200, 100, 0, 64]);
    }

    #[test]
    fn alpha_test_functions() {
        let with = |function| BlendState {
            alpha_test: Some(AlphaCompare {
                function,
                reserved: [0; 3],
                reference: 0.5,
            }),
            ..BlendState::default()
        };
        // The reference 0.5 rounds to 128.
        let passes = |f| [127, 128, 129].map(|a| with(f).passes(a));
        assert_eq!(passes(0), [false; 3]);
        assert_eq!(passes(1), [true, false, false]);
        assert_eq!(passes(2), [true, true, false]);
        assert_eq!(passes(3), [false, true, false]);
        assert_eq!(passes(4), [true, false, true]);
        assert_eq!(passes(5), [false, true, true]);
        assert_eq!(passes(6), [false, false, true]);
        assert_eq!(passes(7), [true; 3]);
        assert!(BlendState::default().passes(0));
    }

    #[test]
    fn from_material() {
        let mut m = fixtures::layout().materials()[1].clone();
        let s = BlendState::new(&m);
        assert_eq!(s.color, BlendMode::DEFAULT);
        assert!(s.alpha_test.is_some());
        m.blend = Some(mode(op::ADD, factor::ONE, factor::ONE));
        m.blend_alpha = None;
        m.alpha_compare = None;
        let s = BlendState::new(&m);
        assert_eq!(s.alpha, s.color);
        assert!(s.alpha_test.is_none());
    }
}
