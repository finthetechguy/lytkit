//! Values of animation curves at a frame.
//!
//! Before the first key a curve holds the first value, and after the last key it holds the last one. A
//! frame within [`KEY_SNAP`] of a key takes that key's value. When two Hermite keys share a frame, the
//! later one wins, so the curve jumps there.

use lytkit_format::animation::{HermiteKey, Keys, StepKey};

/// How close a frame must be to a key to take its value exactly.
pub const KEY_SNAP: f32 = 0.001;

/// The value of a track's curve at `frame`, or 0 if it has no keys.
pub fn evaluate(keys: &Keys, frame: f32) -> f32 {
    match keys {
        Keys::Constant(k) | Keys::Step(k) => step(k, frame),
        Keys::Hermite(k) => hermite(k, frame),
    }
}

/// A curve that holds each value until the next key.
pub fn step(keys: &[StepKey], frame: f32) -> f32 {
    let value = |k: &StepKey| f32::from(k.value);
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return 0.0;
    };
    if keys.len() == 1 || frame <= first.frame {
        return value(first);
    }
    if last.frame <= frame {
        return value(last);
    }
    let (mut left, mut right) = (0, keys.len() - 1);
    while left + 1 != right && left != right {
        let mid = (left + right) / 2;
        if keys[mid].frame > frame {
            right = mid;
        } else {
            left = mid;
        }
    }
    if (frame - keys[right].frame).abs() < KEY_SNAP {
        value(&keys[right])
    } else {
        value(&keys[left])
    }
}

/// A smooth curve through the keys, using each key's slope.
pub fn hermite(keys: &[HermiteKey], frame: f32) -> f32 {
    let (Some(first), Some(last)) = (keys.first(), keys.last()) else {
        return 0.0;
    };
    if keys.len() == 1 || frame <= first.frame {
        return first.value;
    }
    if last.frame <= frame {
        return last.value;
    }
    let (mut left, mut right) = (0, keys.len() - 1);
    while left + 1 != right && left != right {
        let mid = (left + right) / 2;
        if frame <= keys[mid].frame {
            right = mid;
        } else {
            left = mid;
        }
    }
    let (k0, k1) = (&keys[left], &keys[right]);
    if (frame - k1.frame).abs() < KEY_SNAP {
        return match keys.get(right + 1) {
            Some(next) if next.frame == k1.frame => next.value,
            _ => k1.value,
        };
    }
    let t = frame - k0.frame;
    let inv = 1.0 / (k1.frame - k0.frame);
    let tt = t * t * inv;
    let tt2 = tt * inv;
    let ttt2 = t * tt2;
    let ttt3 = ttt2 * inv;
    k0.value * (2.0 * ttt3 - 3.0 * tt2 + 1.0)
        + k1.value * (-2.0 * ttt3 + 3.0 * tt2)
        + k0.slope * (ttt2 - 2.0 * tt + t)
        + k1.slope * (ttt2 - tt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn h(frame: f32, value: f32, slope: f32) -> HermiteKey {
        HermiteKey {
            frame,
            value,
            slope,
        }
    }

    fn s(frame: f32, value: i16) -> StepKey {
        StepKey {
            frame,
            value,
            reserved: 0,
        }
    }

    #[test]
    fn empty_and_single() {
        assert_eq!(evaluate(&Keys::Hermite(vec![]), 3.0), 0.0);
        assert_eq!(evaluate(&Keys::Step(vec![s(5.0, 7)]), 0.0), 7.0);
        assert_eq!(evaluate(&Keys::Hermite(vec![h(5.0, 2.5, 1.0)]), 9.0), 2.5);
    }

    #[test]
    fn steps_hold() {
        let keys = [s(0.0, 1), s(10.0, -2), s(20.0, 3)];
        assert_eq!(step(&keys, -5.0), 1.0);
        assert_eq!(step(&keys, 9.5), 1.0);
        assert_eq!(step(&keys, 9.9995), -2.0, "snaps to the key");
        assert_eq!(step(&keys, 10.0), -2.0);
        assert_eq!(step(&keys, 19.0), -2.0);
        assert_eq!(step(&keys, 25.0), 3.0);
        assert_eq!(evaluate(&Keys::Constant(keys.to_vec()), 15.0), -2.0);
    }

    #[test]
    fn hermite_shapes() {
        // Slopes that match the line between the keys give a straight line.
        let line = [h(0.0, 0.0, 1.0), h(10.0, 10.0, 1.0)];
        for f in [1.0, 2.5, 5.0, 7.75] {
            assert!((hermite(&line, f) - f).abs() < 1e-5, "{f}");
        }
        // Flat slopes ease in and out, and the middle is halfway.
        let ease = [h(0.0, 0.0, 0.0), h(10.0, 8.0, 0.0)];
        assert!((hermite(&ease, 5.0) - 4.0).abs() < 1e-5);
        assert!(hermite(&ease, 1.0) < 0.8);
        assert_eq!(hermite(&ease, -1.0), 0.0);
        assert_eq!(hermite(&ease, 11.0), 8.0);
    }

    #[test]
    fn later_key_wins_on_a_shared_frame() {
        let keys = [
            h(0.0, 0.0, 0.0),
            h(10.0, 5.0, 0.0),
            h(10.0, 20.0, 0.0),
            h(20.0, 20.0, 0.0),
        ];
        assert_eq!(hermite(&keys, 10.0), 20.0);
        assert_eq!(hermite(&keys, 9.9995), 20.0);
        let before = hermite(&keys, 9.0);
        assert!(before > 4.0 && before < 5.0, "{before}");
        assert_eq!(hermite(&keys, 15.0), 20.0);
    }
}
