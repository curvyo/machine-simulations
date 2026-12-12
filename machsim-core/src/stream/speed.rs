//! The playback speed as a factor of real time or `max`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The playback speed: a factor of real time, or as fast as possible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpeedFactor {
    /// Simulated seconds per wall second; positive and finite.
    Factor(f64),
    /// As fast as the server and the client can go.
    Max,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum SpeedRepr {
    Factor(f64),
    Text(String),
}

impl Serialize for SpeedFactor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            SpeedFactor::Factor(factor) => SpeedRepr::Factor(*factor),
            SpeedFactor::Max => SpeedRepr::Text("max".to_owned()),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for SpeedFactor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match SpeedRepr::deserialize(deserializer)? {
            SpeedRepr::Factor(factor) => Ok(SpeedFactor::Factor(factor)),
            SpeedRepr::Text(text) if text == "max" => Ok(SpeedFactor::Max),
            SpeedRepr::Text(text) => Err(serde::de::Error::custom(format!(
                "speed `{text}` is neither a number nor \"max\""
            ))),
        }
    }
}
