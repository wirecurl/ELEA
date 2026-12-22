//! Derived files: thumbnails and previews, rebuilt from the originals whenever they are missing.
//!
//! An asset's files are `<derived>/assets/<last 2 hex of the id>/<id>/`: UUIDv7 ids start with their creation time, so
//! the random end spreads them over the directories. No path comes from client input.

use std::io;
use std::path::{Path, PathBuf};

use uuid::Uuid;

const THUMBNAIL: &str = "thumbnail.jpg";
const PREVIEW: &str = "preview.jpg";

/// The directory of derived files.
#[derive(Debug, Clone)]
pub struct Derived {
    root: PathBuf,
}

/// The rendition of an asset that a client asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rendition {
    /// Fits 512 x 512 pixels.
    Thumbnail,
    /// Fits 2048 x 2048 pixels.
    Preview,
}

impl Derived {
    /// Opens the directory, creating it when missing. The media tools need absolute paths, so the root is resolved.
    /// Blocks.
    pub fn open(dir: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(dir)?;
        Ok(Self { root: dir.canonicalize()? })
    }

    /// The directory that holds the asset's derived files.
    #[must_use]
    pub fn asset_dir(&self, asset: Uuid) -> PathBuf {
        let id = asset.simple().to_string();
        self.root.join("assets").join(&id[id.len() - 2..]).join(asset.to_string())
    }

    #[must_use]
    pub fn path(&self, asset: Uuid, rendition: Rendition) -> PathBuf {
        self.asset_dir(asset).join(match rendition {
            Rendition::Thumbnail => THUMBNAIL,
            Rendition::Preview => PREVIEW,
        })
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{Derived, Rendition};

    #[test]
    fn paths_follow_the_asset_id_below_an_absolute_root() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let derived = Derived::open(&dir.path().join("derived")).expect("open");
        let asset = Uuid::parse_str("01936b2e-0000-7000-8000-0000000000ab").expect("id");

        let thumbnail = derived.path(asset, Rendition::Thumbnail);

        assert!(thumbnail.is_absolute());
        assert!(thumbnail.ends_with("derived/assets/ab/01936b2e-0000-7000-8000-0000000000ab/thumbnail.jpg"));
        assert_eq!(derived.path(asset, Rendition::Preview).with_file_name("thumbnail.jpg"), thumbnail);
    }
}
