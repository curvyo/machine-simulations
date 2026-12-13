//! The tool path so far, as the app draws it.

use std::collections::VecDeque;

use bevy::math::Vec3;
use bevy::prelude::Resource;

/// The trail keeps at most this many points; the oldest are dropped.
pub const TRAIL_CAP: usize = 100_000;
/// A `Position` closer than this (mm) to the last trail point did not move the tool.
const MOVED: f32 = 1e-6;

/// The tool path so far.
#[derive(Resource, Debug)]
pub struct Trail {
    points: VecDeque<Vec3>,
    bounds: Option<(Vec3, Vec3)>,
    /// Shown or hidden; the points stay either way.
    pub visible: bool,
}

impl Default for Trail {
    fn default() -> Self {
        Trail {
            points: VecDeque::new(),
            bounds: None,
            visible: true,
        }
    }
}

impl Trail {
    /// Adds a point if the tool moved since the last one.
    pub fn push(&mut self, point: Vec3) {
        if self
            .points
            .back()
            .is_some_and(|last| last.distance(point) <= MOVED)
        {
            return;
        }
        if self.points.len() == TRAIL_CAP {
            self.points.pop_front();
        }
        self.points.push_back(point);
        self.bounds = Some(self.bounds.map_or((point, point), |(low, high)| {
            (low.min(point), high.max(point))
        }));
    }

    /// Forgets every point.
    pub fn clear(&mut self) {
        self.points.clear();
        self.bounds = None;
    }

    /// The box around every point pushed since the last clear (points dropped at the cap stay in it).
    #[must_use]
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.bounds
    }

    /// The points, oldest first.
    pub fn points(&self) -> impl ExactSizeIterator<Item = &Vec3> {
        self.points.iter()
    }

    /// How many points there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }
}
