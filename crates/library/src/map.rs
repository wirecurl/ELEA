//! The tiles of the map of an Elea account. They come from the account's server, never from a tile server directly, so
//! no third party learns which places the household looks at. A tile once seen shows offline as well.

use std::sync::Arc;
use std::time::Duration;

use elea_protocol::MapLanguage;

use crate::backend::Backend;
use crate::error::Result;
use crate::{Inner, Session};

/// How long the server says a tile stays right.
const FRESH: Duration = Duration::from_secs(24 * 3600);

/// The closest zoom level of the standard map.
const MAX_ZOOM: u8 = 19;

/// How the server draws the map for this app, whose interface is dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Style {
    /// Of the names on it.
    pub language: MapLanguage,
    /// Drawn for a dense screen, with twice the pixels each way.
    pub is_double: bool,
}

impl Style {
    /// The languages, as the server and [`Style::name`] write them.
    const LANGUAGES: [(MapLanguage, &str); 2] = [(MapLanguage::English, "en"), (MapLanguage::German, "de")];

    /// For an interface in the language with this ISO 639-1 code; the map has English names for those it does not know.
    pub fn new(language: &str, is_double: bool) -> Self {
        let known = Self::LANGUAGES.into_iter().find(|(_, code)| *code == language);
        Self { language: known.map_or(MapLanguage::English, |(language, _)| language), is_double }
    }

    /// What the server is asked for.
    pub fn query(self) -> [(&'static str, &'static str); 3] {
        [("theme", "dark"), ("language", self.code()), ("scale", self.scale())]
    }

    /// Tells it apart in addresses and in the cache.
    pub fn name(self) -> String {
        format!("dark-{}-{}", self.code(), self.scale())
    }

    fn parse(name: &str) -> Option<Self> {
        let styles = Self::LANGUAGES
            .into_iter()
            .flat_map(|(language, _)| [false, true].map(|is_double| Self { language, is_double }));
        styles.into_iter().find(|style| style.name() == name)
    }

    fn code(self) -> &'static str {
        match self.language {
            MapLanguage::English => "en",
            MapLanguage::German => "de",
        }
    }

    fn scale(self) -> &'static str {
        if self.is_double { "2" } else { "1" }
    }
}

/// A tile that exists on the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Tile {
    pub style: Style,
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl Tile {
    /// Reads the last parts of a tile's address, such as `dark-en-2`, `3`, `2` and `1.png`.
    pub fn parse(style: &str, z: &str, x: &str, y: &str) -> Option<Self> {
        let tile = Self {
            style: Style::parse(style)?,
            z: z.parse().ok()?,
            x: x.parse().ok()?,
            y: y.strip_suffix(".png")?.parse().ok()?,
        };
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
    let Some(Session { backend: Backend::Elea(client), stay, .. }) = inner.live_session() else { return Ok(None) };
    let png = inner.noting(&client, client.map_tile(tile).await)?;
    // The map shows it even when the disk is full.
    let kept = stay.keep(|| drop(inner.media.keep_tile(tile, &png)));
    Ok(kept.map(|()| png))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLE: Style = Style { language: MapLanguage::English, is_double: false };

    #[test]
    fn only_tiles_of_the_map_have_an_address() {
        let parse = |z, x, y| Tile::parse("dark-en-1", z, x, y);
        assert_eq!(parse("3", "2", "1.png"), Some(Tile { style: STYLE, z: 3, x: 2, y: 1 }));
        assert_eq!(parse("0", "0", "0.png"), Some(Tile { style: STYLE, z: 0, x: 0, y: 0 }));
        assert!(parse("19", "524287", "524287.png").is_some());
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
            assert_eq!(parse(z, x, y), None, "{z}/{x}/{y}");
        }
        for style in ["", "dark", "dark-en", "light-en-1", "dark-fr-1", "dark-en-3", "dark-en-1-", ".."] {
            assert_eq!(Tile::parse(style, "3", "2", "1.png"), None, "{style}");
        }
    }

    #[test]
    fn each_style_has_a_name_and_a_query_of_its_own() {
        let cases = [
            ("en", false, "dark-en-1", MapLanguage::English),
            ("en", true, "dark-en-2", MapLanguage::English),
            ("de", false, "dark-de-1", MapLanguage::German),
            ("de", true, "dark-de-2", MapLanguage::German),
        ];
        for (code, is_double, name, language) in cases {
            let style = Style::new(code, is_double);
            assert_eq!(style, Style { language, is_double });
            assert_eq!(style.name(), name);
            assert_eq!(Style::parse(name), Some(style));
            let scale = if is_double { "2" } else { "1" };
            assert_eq!(style.query(), [("theme", "dark"), ("language", code), ("scale", scale)]);
        }
        for unknown in ["fr", "", "EN"] {
            assert_eq!(Style::new(unknown, false), STYLE, "{unknown}");
        }
    }
}
