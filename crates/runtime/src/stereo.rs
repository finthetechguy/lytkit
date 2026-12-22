//! The stereo camera: how far each eye's image moves a pane sideways by its depth.
//!
//! A pane above Z = 0 comes out of the screen, a pane below it goes in, and one at Z = 0 stays on the
//! screen.

/// The image being drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Eye {
    /// One image for both eyes, without shifts.
    #[default]
    None,
    /// The left eye's image.
    Left,
    /// The right eye's image.
    Right,
}

/// Where the camera is, and the console's stereo settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StereoCamera {
    /// Distance from the camera to the plane at Z = 0.
    pub base_distance: f32,
    /// Distance from the camera to the plane whose parallax reaches the limit.
    pub far_distance: f32,
    /// Height of the screen in millimetres.
    pub screen_height: f32,
    /// Largest distance between the two images in millimetres.
    pub parallax_limit: f32,
}

impl Default for StereoCamera {
    /// The camera at 120 units, with the settings of a console whose screen is 46.08 mm high.
    fn default() -> StereoCamera {
        StereoCamera {
            base_distance: 120.0,
            far_distance: 1000.0,
            screen_height: 46.08,
            parallax_limit: 10.0,
        }
    }
}

/// Height of the screen in layout units.
const SCREEN_UNITS: f32 = 240.0;

impl StereoCamera {
    /// One eye's parallax in layout units, for a 3D slider position from 0 to 1.
    pub fn parallax(&self, slider: f32) -> f32 {
        if self.far_distance <= self.base_distance || self.screen_height <= 0.0 {
            return 0.0;
        }
        let limit = self.parallax_limit * SCREEN_UNITS / self.screen_height;
        slider.clamp(0.0, 1.0) * 0.5 * limit * self.far_distance
            / (self.far_distance - self.base_distance)
    }

    /// The sideways shift of a pane at depth `z`. The parallax is negative for the left eye.
    pub fn shift(&self, parallax: f32, z: f32) -> f32 {
        let distance = libm::fabsf(self.base_distance - z);
        if distance > 0.0 {
            parallax * (1.0 - self.base_distance / distance)
        } else {
            0.0
        }
    }
}

/// One eye's view: what a renderer needs to shift panes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StereoView {
    /// The image being drawn.
    pub eye: Eye,
    /// The 3D slider position, from 0 to 1.
    pub slider: f32,
    /// The camera.
    pub camera: StereoCamera,
}

impl StereoView {
    /// An eye's view with the default camera.
    pub fn new(eye: Eye, slider: f32) -> StereoView {
        StereoView {
            eye,
            slider,
            camera: StereoCamera::default(),
        }
    }

    /// The sideways shift, in layout units, of a pane whose global matrix has the depth `z`.
    pub fn shift(&self, z: f32) -> f32 {
        let parallax = self.camera.parallax(self.slider);
        match self.eye {
            Eye::None => 0.0,
            Eye::Left => self.camera.shift(-parallax, z),
            Eye::Right => self.camera.shift(parallax, z),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn parallax_follows_the_slider() {
        let camera = StereoCamera::default();
        let full = camera.parallax(1.0);
        assert!(near(full, 29.5928), "{full}");
        assert!(near(camera.parallax(0.5), full / 2.0));
        assert_eq!(camera.parallax(0.0), 0.0);
        assert_eq!(camera.parallax(2.0), full);
        let flat = StereoCamera {
            far_distance: 120.0,
            ..camera
        };
        assert_eq!(flat.parallax(1.0), 0.0);
    }

    #[test]
    fn shift_follows_the_depth() {
        let camera = StereoCamera::default();
        let full = camera.parallax(1.0);
        assert_eq!(camera.shift(full, 0.0), 0.0);
        assert!(near(camera.shift(full, 5.0), -1.2866));
        assert!(camera.shift(-full, 5.0) > 0.0);
        assert!(camera.shift(-full, -30.0) < 0.0);
        // At the far plane each eye moves by half the limit.
        assert!(near(
            camera.shift(full, 120.0 - 1000.0),
            0.5 * 10.0 * 240.0 / 46.08
        ));
        assert_eq!(camera.shift(full, 120.0), 0.0);
    }

    #[test]
    fn eyes_move_apart() {
        let left = StereoView::new(Eye::Left, 1.0).shift(5.0);
        assert!(near(left, 1.2866), "{left}");
        assert_eq!(StereoView::new(Eye::Right, 1.0).shift(5.0), -left);
        assert_eq!(StereoView::new(Eye::None, 1.0).shift(5.0), 0.0);
        assert_eq!(StereoView::default().shift(5.0), 0.0);
    }
}
