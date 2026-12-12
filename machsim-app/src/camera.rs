//! The orbit camera: position from yaw, pitch and distance around a target, and the mouse maths.

use bevy::camera::{CameraProjection, PerspectiveProjection};
use bevy::math::{Mat4, Vec3};
use bevy::prelude::{Resource, Transform};

/// Degrees of yaw and of pitch per pixel of mouse drag.
pub const DEGREES_PER_PIXEL: f32 = 0.4;
/// Pitch stays inside this many degrees either way.
pub const PITCH_LIMIT: f32 = 89.0;
/// Nearest and farthest distance to the target (mm).
pub const DISTANCE_RANGE: (f32, f32) = (50.0, 5_000.0);
/// Vertical field of view in degrees.
pub const FOV_Y_DEGREES: f32 = 45.0;
/// The distance grows by this factor per line of wheel.
const ZOOM_PER_LINE: f32 = 1.1;
/// Panning moves the target by this fraction of the distance per pixel.
const PAN_PER_PIXEL: f32 = 0.001;
/// Room around the framed box.
const FRAME_MARGIN: f32 = 1.08;

/// A named viewing direction (keys `1`, `3`, `7`, `0`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// Looking along +Y.
    Front,
    /// Looking from +X.
    Side,
    /// Looking down.
    Top,
    /// Yaw 45 degrees, pitch 30 degrees.
    Isometric,
}

/// The camera orbits `target`; Z is up, yaw 0 looks along +Y from the front.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    /// The point looked at (mm).
    pub target: Vec3,
    /// Degrees around Z.
    pub yaw: f32,
    /// Degrees above the horizon.
    pub pitch: f32,
    /// Distance from the target (mm).
    pub distance: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        OrbitCamera {
            target: Vec3::ZERO,
            yaw: 45.0,
            pitch: 30.0,
            distance: 600.0,
        }
    }
}

impl OrbitCamera {
    /// The camera's world transform.
    #[must_use]
    pub fn transform(&self) -> Transform {
        let (yaw, pitch) = (self.yaw.to_radians(), self.pitch.to_radians());
        let offset = Vec3::new(
            yaw.sin() * pitch.cos(),
            -yaw.cos() * pitch.cos(),
            pitch.sin(),
        );
        Transform::from_translation(self.target + offset * self.distance)
            .looking_at(self.target, Vec3::Z)
    }

    /// A mouse drag with the left button: orbit.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw + dx * DEGREES_PER_PIXEL).rem_euclid(360.0);
        self.pitch = (self.pitch + dy * DEGREES_PER_PIXEL).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// A mouse drag with the right or middle button: move the target in the view plane.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let rotation = self.transform().rotation;
        let scale = self.distance * PAN_PER_PIXEL;
        self.target += rotation * Vec3::new(-dx * scale, dy * scale, 0.0);
    }

    /// The wheel, in lines; positive zooms in.
    pub fn zoom(&mut self, lines: f32) {
        self.distance =
            (self.distance * ZOOM_PER_LINE.powf(-lines)).clamp(DISTANCE_RANGE.0, DISTANCE_RANGE.1);
    }

    /// Looks at the box from the current direction, from far enough that all its corners are in view.
    pub fn frame(&mut self, min: Vec3, max: Vec3, aspect: f32) {
        self.target = (min + max) / 2.0;
        let radius = (max - min).length() / 2.0;
        let half_y = (FOV_Y_DEGREES.to_radians() / 2.0).tan();
        let half = half_y.min(half_y * aspect);
        // A sphere around the box that fits the narrower field of view holds every corner.
        let distance = radius * (1.0 + half * half).sqrt() / half;
        self.distance = (distance * FRAME_MARGIN).clamp(DISTANCE_RANGE.0, DISTANCE_RANGE.1);
    }

    /// Turns to a named direction, keeping target and distance.
    pub fn view(&mut self, view: View) {
        let (yaw, pitch) = match view {
            View::Front => (0.0, 0.0),
            View::Side => (90.0, 0.0),
            View::Top => (0.0, PITCH_LIMIT),
            View::Isometric => (45.0, 30.0),
        };
        self.yaw = yaw;
        self.pitch = pitch;
    }

    /// The projection times the view matrix, to check what is in view.
    #[must_use]
    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        let projection = PerspectiveProjection {
            fov: FOV_Y_DEGREES.to_radians(),
            aspect_ratio: aspect,
            ..PerspectiveProjection::default()
        };
        projection.get_clip_from_view() * self.transform().to_matrix().inverse()
    }
}

/// Which mouse button a drag belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drag {
    /// Left: orbit.
    Orbit,
    /// Right or middle: pan.
    Pan,
}

/// Remembers where the current drag started: a drag that starts over a panel moves nothing.
#[derive(Resource, Default, Debug)]
pub struct DragState {
    active: Option<Drag>,
}

impl DragState {
    /// A button went down; `over_ui` says whether the pointer was over a panel.
    pub fn press(&mut self, drag: Drag, over_ui: bool) {
        if self.active.is_none() && !over_ui {
            self.active = Some(drag);
        }
    }

    /// A button went up.
    pub fn release(&mut self, drag: Drag) {
        if self.active == Some(drag) {
            self.active = None;
        }
    }

    /// Moves the camera by the pointer's motion, if a drag is on.
    pub fn motion(&self, camera: &mut OrbitCamera, dx: f32, dy: f32) {
        match self.active {
            Some(Drag::Orbit) => camera.orbit(dx, dy),
            Some(Drag::Pan) => camera.pan(dx, dy),
            None => {}
        }
    }
}
