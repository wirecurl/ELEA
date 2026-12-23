//! The tiles of the map of an Elea account. They come from the account's server, never from a tile server directly, so
//! no third party learns which places the household looks at. A tile once seen shows offline as well.

use std::sync::Arc;
use std::time::Duration;

use crate::backend::Backend;
use crate::error::Result;
use crate::{Inner, Session};

/// How long the server says a tile stays right.
const FRESH: Duration = Duration::from_secs(24 * 3600);

/// The closest zoom level of the standard map.
const MAX_ZOOM: u8 = 19;

/// A tile that exists on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tile {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl Tile {
    /// Reads the last parts of a tile's address, such as `3`, `2` and `1.png`.
    pub fn parse(z: &str, x: &str, y: &str) -> Option<Self> {
        let tile = Self { z: z.parse().ok()?, x: x.parse().ok()?, y: y.strip_suffix(".png")?.parse().ok()? };
        let side = 1_u32.checked_shl(tile.z.into())?;
        (tile.z <= MAX_ZOOM && tile.x < side && tile.y < side).then_some(tile)
    }
}

/// The tile as PNG for the Elea account signed in, from the cache or its server; `None` when neither has it. A copy
/// older than a day is shown at once and replaced for the next time, so what was seen never waits for the server.
pub(crate) async fn tile(inner: &Arc<Inner>, tile: Tile) -> Option<Vec<u8>> {
    let Session { backend: Backend::Elea(_), .. } = inner.session()? else { return None };
    // A cache that cannot be read is no reason to go without the map.
    let Some((png, age)) = inner.media.tile(tile).ok().flatten() else {
        return fetch(inner, tile).await.ok().flatten();
    };
    if age >= FRESH {
        let inner = Arc::clone(inner);
        tokio::spawn(async move { fetch(&inner, tile).await });
    }
    Some(png)
}

/// Gets the tile from the server and keeps it; `None` while the account cannot ask it.
async fn fetch(inner: &Inner, tile: Tile) -> Result<Option<Vec<u8>>> {
    let Some(Session { backend: Backend::Elea(client), file }) = inner.live_session() else { return Ok(None) };
    let png = inner.noting(&client, client.map_tile(tile).await)?;
    // Signing out empties the cache; an answer that comes after it must not leave a trace there.
    if inner.session().is_some_and(|session| session.file.secret_name() == file.secret_name()) {
        // The map shows it even when the disk is full.
        let _ = inner.media.keep_tile(tile, &png);
    }
    Ok(Some(png))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tiles_of_the_map_have_an_address() {
        assert_eq!(Tile::parse("3", "2", "1.png"), Some(Tile { z: 3, x: 2, y: 1 }));
        assert_eq!(Tile::parse("0", "0", "0.png"), Some(Tile { z: 0, x: 0, y: 0 }));
        assert!(Tile::parse("19", "524287", "524287.png").is_some());
        for (z, x, y) in [
            ("20", "0", "0.png"),
            ("32", "0", "0.png"),
            ("256", "0", "0.png"),
            ("0", "1", "0.png"),
            ("3", "8", "0.png"),
            ("3", "0", "8.png"),
            ("3", "-1", "0.png"),
            ("3", "2", "1"),
            ("3", "2", "1.jpg"),
            ("3", "..", "1.png"),
            ("", "", ".png"),
        ] {
            assert_eq!(Tile::parse(z, x, y), None, "{z}/{x}/{y}");
        }
    }
}
