//! The cutting tools as solids of revolution: flat end mill, ball end mill and V-bit.

use crate::{Degrees, Mm};

/// Limits of a V-bit's included angle in degrees.
const V_ANGLE_MIN: f64 = 10.0;
const V_ANGLE_MAX: f64 = 170.0;

/// The shape of a tool's tip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolKind {
    /// Flat end mill: a cylinder with a flat bottom.
    Flat,
    /// Ball end mill: a cylinder with a hemisphere tip.
    Ball,
    /// V-bit: a cylinder with a cone tip.
    V,
}

/// A tool that cannot exist.
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum ToolError {
    /// The diameter is not a positive finite number.
    #[error("tool diameter {} mm must be positive", .0.0)]
    Diameter(Mm),
    /// The V angle is outside 10 to 170 degrees.
    #[error("V angle {} degrees is outside 10 to 170", .0.0)]
    Angle(Degrees),
}

/// A tool: its kind, diameter and, for a V-bit, the included angle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tool {
    kind: ToolKind,
    diameter: Mm,
    angle: Option<Degrees>,
    /// Height gained per mm of horizontal distance from the axis (V-bit only): `1 / tan(angle / 2)`.
    slope: f64,
}

fn checked_diameter(diameter: Mm) -> Result<Mm, ToolError> {
    if diameter.0.is_finite() && diameter.0 > 0.0 {
        Ok(diameter)
    } else {
        Err(ToolError::Diameter(diameter))
    }
}

impl Tool {
    /// A flat end mill.
    ///
    /// # Errors
    /// [`ToolError::Diameter`] for a diameter that is not positive and finite.
    pub fn flat(diameter: Mm) -> Result<Tool, ToolError> {
        Ok(Tool {
            kind: ToolKind::Flat,
            diameter: checked_diameter(diameter)?,
            angle: None,
            slope: 0.0,
        })
    }

    /// A ball end mill.
    ///
    /// # Errors
    /// [`ToolError::Diameter`] for a diameter that is not positive and finite.
    pub fn ball(diameter: Mm) -> Result<Tool, ToolError> {
        Ok(Tool {
            kind: ToolKind::Ball,
            diameter: checked_diameter(diameter)?,
            angle: None,
            slope: 0.0,
        })
    }

    /// A V-bit with an included angle of 10 to 170 degrees.
    ///
    /// # Errors
    /// [`ToolError`] for a bad diameter or angle.
    pub fn v(diameter: Mm, angle: Degrees) -> Result<Tool, ToolError> {
        let diameter = checked_diameter(diameter)?;
        if !(angle.0 >= V_ANGLE_MIN && angle.0 <= V_ANGLE_MAX) {
            return Err(ToolError::Angle(angle));
        }
        Ok(Tool {
            kind: ToolKind::V,
            diameter,
            angle: Some(angle),
            slope: 1.0 / (angle.0.to_radians() / 2.0).tan(),
        })
    }

    /// The tool of a tool number without a table entry: a flat 6 mm end mill (Proposal).
    #[must_use]
    pub fn default_flat() -> Tool {
        Tool {
            kind: ToolKind::Flat,
            diameter: Mm(6.0),
            angle: None,
            slope: 0.0,
        }
    }

    /// The tip shape.
    #[must_use]
    pub fn kind(&self) -> ToolKind {
        self.kind
    }

    /// The diameter.
    #[must_use]
    pub fn diameter(&self) -> Mm {
        self.diameter
    }

    /// The included angle of a V-bit.
    #[must_use]
    pub fn angle(&self) -> Option<Degrees> {
        self.angle
    }

    /// Half the diameter.
    #[must_use]
    pub fn radius(&self) -> Mm {
        Mm(self.diameter.0 / 2.0)
    }

    pub(crate) fn slope(&self) -> f64 {
        self.slope
    }

    /// Height of the tool surface above its tip at horizontal distance `d` (mm) from the axis, `d` within the radius.
    pub(crate) fn surface(&self, d: f64) -> f64 {
        let r = self.radius().0;
        let d = d.clamp(0.0, r);
        match self.kind {
            ToolKind::Flat => 0.0,
            ToolKind::Ball => r - (r * r - d * d).max(0.0).sqrt(),
            ToolKind::V => d * self.slope,
        }
    }
}
