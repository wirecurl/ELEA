//! Edits that start from the sensor data of a RAW.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The one way there is to start an edit from the sensor data. Another one will get another number.
pub const RAW_PROCESS: u8 = 1;

/// How the picture of a photo comes from the sensor data of its RAW, for an editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum SensorLight {
    /// The light is there.
    Ready {
        /// The way of starting from the data that this is for.
        process: u8,
        /// What makes the colours of the picture of the light. The crate `elea-color` reads it.
        #[schema(value_type = Object)]
        rendering: serde_json::Value,
    },
    /// No edit can start from the data.
    Refused { reason: RawRefusal },
}

/// Why no edit can start from the sensor data of a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum RawRefusal {
    /// The camera or its format is not known.
    Unsupported,
    Damaged,
    TooLarge,
    /// The camera made more of the light than can be followed, as phones do that brighten parts of a photo on their own.
    Unlike,
}
