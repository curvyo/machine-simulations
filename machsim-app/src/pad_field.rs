//! The fields of the Probes section as numbers: the centres of the touch plate and the tool setter (spec hzak criterion 28).

use machsim_core::Mm;
use machsim_core::job::{COORDINATE, JobValues};

use crate::job_edit::{Typed, format_mm};

/// The fields of the Probes section: the centres of the touch plate and the tool setter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadField {
    /// The plate's X.
    PlateX,
    /// The plate's Y.
    PlateY,
    /// The setter's X.
    SetterX,
    /// The setter's Y.
    SetterY,
}

/// The pad fields in the order they are shown.
pub const PAD_FIELDS: [PadField; 4] = [
    PadField::PlateX,
    PadField::PlateY,
    PadField::SetterX,
    PadField::SetterY,
];

impl PadField {
    /// The name the job file and the server's errors use.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            PadField::PlateX | PadField::PlateY => "touch_plate",
            PadField::SetterX | PadField::SetterY => "tool_setter",
        }
    }

    /// The label of the field.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            PadField::PlateX | PadField::SetterX => "X",
            PadField::PlateY | PadField::SetterY => "Y",
        }
    }

    /// The range the field takes, as a sentence.
    #[must_use]
    pub fn range_text(self) -> String {
        format!(
            "{} to {} mm",
            format_mm(COORDINATE.0),
            format_mm(COORDINATE.1)
        )
    }

    /// The value of the field in the job; `None` when the machine has no such pad.
    #[must_use]
    pub fn get(self, values: &JobValues) -> Option<f64> {
        match self {
            PadField::PlateX => values.plate.map(|p| p.x.0),
            PadField::PlateY => values.plate.map(|p| p.y.0),
            PadField::SetterX => values.setter.map(|p| p.x.0),
            PadField::SetterY => values.setter.map(|p| p.y.0),
        }
    }
}

/// The job with a pad field set; `None` when the machine has no such pad.
#[must_use]
pub fn with_pad_field(values: &JobValues, field: PadField, value: f64) -> Option<JobValues> {
    let mut out = values.clone();
    let slot = match field {
        PadField::PlateX | PadField::PlateY => out.plate.as_mut()?,
        PadField::SetterX | PadField::SetterY => out.setter.as_mut()?,
    };
    match field {
        PadField::PlateX | PadField::SetterX => slot.x = Mm(value),
        PadField::PlateY | PadField::SetterY => slot.y = Mm(value),
    }
    Some(out)
}

/// What `text` typed into a pad field means for the job `values`.
#[must_use]
pub fn commit_pad_text(values: &JobValues, field: PadField, text: &str) -> Typed {
    let Some(current) = field.get(values) else {
        return Typed::Unchanged;
    };
    let typed = text.trim().trim_end_matches("mm").trim();
    let Some(value) = typed
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && (COORDINATE.0..=COORDINATE.1).contains(v))
    else {
        return Typed::Invalid(field.range_text());
    };
    if (current - value).abs() < 1e-9 || typed == format_mm(current) {
        return Typed::Unchanged;
    }
    with_pad_field(values, field, value).map_or(Typed::Unchanged, Typed::Send)
}

/// The position of `field` in [`PAD_FIELDS`].
#[must_use]
pub fn pad_index_of(field: PadField) -> usize {
    PAD_FIELDS.iter().position(|f| *f == field).unwrap_or(0)
}
