//! What a user says of their trips. The trips are the server's; what waits in the queue is laid over them.

use elea_protocol::{Command, TripHiding, TripName};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "snake_case")]
pub(crate) enum TripChange {
    /// Without a name it takes the one away.
    Rename {
        trip: Uuid,
        name: Option<String>,
    },
    Hide {
        trip: Uuid,
        hidden: bool,
    },
}

impl TripChange {
    pub fn trip(&self) -> Uuid {
        match self {
            Self::Rename { trip, .. } | Self::Hide { trip, .. } => *trip,
        }
    }

    pub fn command(&self) -> Command {
        match self {
            Self::Rename { trip, name } => Command::RenameTrip(TripName { trip_id: *trip, name: name.clone() }),
            Self::Hide { trip, hidden } => Command::SetTripHidden(TripHiding { trip_id: *trip, hidden: *hidden }),
        }
    }
}
