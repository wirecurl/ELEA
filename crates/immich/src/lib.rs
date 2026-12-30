//! A typed client for the parts of the Immich API that Elea uses.
//!
//! Responses are parsed into plain Rust types and rejected when they do not match. A client
//! created with [`Access::ReadOnly`] refuses every request that would change the server before
//! anything is sent; it reads and searches.

mod address;
mod client;
mod error;
mod model;

pub use address::{AddressProblem, is_local, parse_server_address};
pub use client::{Client, Download, MINIMUM_VERSION, is_id};
pub use error::Error;
pub use model::{
    Access, Album, ApiKey, AssetChanges, AssetDetails, AssetKind, AssetPage, BucketFilter, Location, MediaSize, Memory,
    MemoryKind, OwnedAsset, Person, PersonRef, ServerFeatures, ServerVersion, TimeBucket, TimelineAsset, User,
    Visibility,
};
