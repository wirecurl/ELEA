//! Which photo or video of an import an `.xmp` file goes with, told by the names in its folder.
//!
//! darktable and digiKam write `IMG_1.CR2.xmp`, which names its photo. The programs of Adobe write `IMG_1.xmp`, which
//! may be that of a RAW, of the JPEG beside it or of a video, and mostly say in it which one. An `.xmp` file that could
//! be that of several goes with none.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use elea_protocol::ImportReason;

use super::sniff;
use crate::db::import_entries::EntryKind;

/// Where Adobe's programs write the extension of the file they mean.
const EXTENSION: &str = "SidecarForExtension";
/// The most characters such an extension has.
const LONGEST_EXTENSION: usize = 8;

/// A photo or video of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Media {
    pub id: i64,
    pub name: String,
    pub kind: EntryKind,
    pub sha256: Option<String>,
}

/// An `.xmp` file of the same folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Xmp {
    pub id: i64,
    pub name: String,
    /// The extension of its photo, when it names one.
    pub beside: Option<String>,
}

/// The files a name may mean. Those with the same bytes are one.
#[derive(Debug, Clone, Copy)]
enum Meant<'a> {
    One(&'a Media),
    Several,
}

impl Meant<'_> {
    fn id(self) -> Result<i64, ImportReason> {
        match self {
            Self::One(media) => Ok(media.id),
            Self::Several => Err(ImportReason::SidecarAmbiguous),
        }
    }
}

fn note<'a, K: Eq + std::hash::Hash>(names: &mut HashMap<K, Meant<'a>>, name: K, media: &'a Media) {
    match names.entry(name) {
        Entry::Vacant(free) => {
            free.insert(Meant::One(media));
        }
        Entry::Occupied(mut taken) => {
            if let Meant::One(other) = taken.get()
                && (other.sha256.is_none() || other.sha256 != media.sha256)
            {
                taken.insert(Meant::Several);
            }
        }
    }
}

/// What an `.xmp` file without a word about its photo is taken for, first of all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Rank {
    Raw,
    Photo,
    /// Only without a photo of the name: beside one it is mostly the moving part of a Live Photo.
    Video,
}

/// The photo or video each of the `.xmp` files goes with, or why it goes with none. Upper and lower case are the same.
pub fn relate(media: &[Media], xmp: &[Xmp]) -> Vec<Result<i64, ImportReason>> {
    let (mut by_name, mut by_stem) = (HashMap::new(), HashMap::new());
    for found in media {
        let name = found.name.to_lowercase();
        let rank = match found.kind {
            EntryKind::Video => Rank::Video,
            _ if sniff::is_raw(&name) => Rank::Raw,
            _ => Rank::Photo,
        };
        let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem).to_owned();
        note(&mut by_stem, (stem, rank), found);
        note(&mut by_name, name, found);
    }
    xmp.iter()
        .map(|xmp| {
            let name = xmp.name.to_lowercase();
            let stem = name.strip_suffix(".xmp").unwrap_or(&name);
            let meant = if let Some(named) = by_name.get(stem) {
                Some(named)
            } else if sniff::by_name(stem) != EntryKind::Other {
                None
            } else if let Some(extension) = &xmp.beside {
                by_name.get(&format!("{stem}.{extension}"))
            } else {
                [Rank::Raw, Rank::Photo, Rank::Video].into_iter().find_map(|rank| by_stem.get(&(stem.to_owned(), rank)))
            };
            meant.map_or(Err(ImportReason::SidecarAlone), |meant| meant.id())
        })
        .collect()
}

/// The extension of the photo an `.xmp` file says it is for, in lower case.
pub fn beside(xmp: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(xmp);
    let (_, rest) = text.split_once(EXTENSION)?;
    let rest = rest.trim_start();
    // An attribute, or an element of its own.
    let value = match rest.strip_prefix('=') {
        Some(rest) => {
            let rest = rest.trim_start();
            let quote = rest.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
            rest[1..].split(quote).next()?
        }
        None => rest.strip_prefix('>')?.split('<').next()?,
    };
    let value = value.trim();
    let is_extension =
        (1..=LONGEST_EXTENSION).contains(&value.len()) && value.chars().all(|c| c.is_ascii_alphanumeric());
    is_extension.then(|| value.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use elea_protocol::ImportReason::{self, SidecarAlone, SidecarAmbiguous};

    use super::{EntryKind, Media, Xmp, beside, relate, sniff};

    /// What the `.xmp` file goes with in a folder with these files, whose bytes are the word after the name if it has one.
    fn related(xmp: &str, says: Option<&str>, folder: &[&str]) -> Result<String, ImportReason> {
        let media: Vec<_> = (0..)
            .zip(folder)
            .map(|(id, file)| {
                let (name, bytes) = file.split_once(' ').unwrap_or((file, file));
                let kind = if sniff::by_name(name) == EntryKind::Video { EntryKind::Video } else { EntryKind::Photo };
                Media { id, name: name.to_owned(), kind, sha256: (bytes != "broken").then(|| bytes.to_owned()) }
            })
            .collect();
        let xmp = Xmp { id: 9, name: xmp.to_owned(), beside: says.map(str::to_owned) };
        let related = relate(&media, &[xmp]).pop().expect("one");
        related.map(|id| media.into_iter().find(|media| media.id == id).expect("one of them").name)
    }

    #[test]
    fn an_xmp_file_goes_with_the_one_photo_it_can_be_of() {
        let raw_and_jpeg = ["IMG_1.CR2", "IMG_1.JPG"];
        for (xmp, says, folder, expected) in [
            ("IMG_1.CR2.xmp", None, &raw_and_jpeg[..], Ok("IMG_1.CR2")),
            ("img_1.jpg.XMP", None, &raw_and_jpeg, Ok("IMG_1.JPG")),
            ("IMG_1.xmp", None, &raw_and_jpeg, Ok("IMG_1.CR2")),
            ("IMG_1.xmp", Some("jpg"), &raw_and_jpeg, Ok("IMG_1.JPG")),
            ("IMG_1.xmp", Some("nef"), &raw_and_jpeg, Err(SidecarAlone)),
            // The name counts, whatever the file says.
            ("IMG_1.JPG.xmp", Some("cr2"), &raw_and_jpeg, Ok("IMG_1.JPG")),
            ("IMG_1.NEF.xmp", None, &["IMG_1.NEF.jpg"], Err(SidecarAlone)),
            // darktable numbers the further versions of a photo.
            ("IMG_1_01.CR2.xmp", None, &raw_and_jpeg, Err(SidecarAlone)),
            ("IMG_2.xmp", None, &raw_and_jpeg, Err(SidecarAlone)),
            ("IMG_1.xmp", None, &["IMG_1.jpg", "IMG_1.png"], Err(SidecarAmbiguous)),
            ("IMG_1.xmp", None, &["IMG_1.dng", "IMG_1.cr3"], Err(SidecarAmbiguous)),
            ("IMG_1.xmp", Some("png"), &["IMG_1.jpg", "IMG_1.png"], Ok("IMG_1.png")),
            ("IMG_1.xmp", None, &["IMG_1.mov", "IMG_1.heic"], Ok("IMG_1.heic")),
            ("IMG_1.xmp", None, &["IMG_1.mov"], Ok("IMG_1.mov")),
            ("IMG_1.xmp", None, &["IMG_1.mov", "IMG_1.mp4"], Err(SidecarAmbiguous)),
            // Copies are one photo, files that cannot be read are not known to be.
            ("IMG_1.xmp", None, &["IMG_1.jpg same", "IMG_1.jpeg same"], Ok("IMG_1.jpg")),
            ("IMG_1.xmp", None, &["IMG_1.jpg broken", "IMG_1.jpeg broken"], Err(SidecarAmbiguous)),
            ("IMG_1.jpg.xmp", None, &["IMG_1.jpg one", "IMG_1.JPG other"], Err(SidecarAmbiguous)),
            ("IMG_1.xmp", None, &["a.jpg same", "a.jpg other", "a.jpg same", "IMG_1.jpg"], Ok("IMG_1.jpg")),
            ("a.xmp", None, &["a.jpg same", "a.jpg other", "a.jpg same"], Err(SidecarAmbiguous)),
            ("Fest_1.5.xmp", None, &["Fest_1.5.jpg", "Fest_1.jpg"], Ok("Fest_1.5.jpg")),
            ("ÄRGER.xmp", None, &["ärger.jpg"], Ok("ärger.jpg")),
        ] {
            assert_eq!(related(xmp, says, folder), expected.map(str::to_owned), "{xmp} {says:?} among {folder:?}");
        }
    }

    #[test]
    fn the_extension_of_the_photo_is_read_in_every_form() {
        for (xmp, expected) in [
            (r#"<rdf:Description photoshop:SidecarForExtension="CR2" x="y"/>"#, Some("cr2")),
            ("<rdf:Description photoshop:SidecarForExtension = 'DNG'/>", Some("dng")),
            ("<photoshop:SidecarForExtension> NEF\n</photoshop:SidecarForExtension>", Some("nef")),
            ("<photoshop:SidecarForExtension/>", None),
            (r#"photoshop:SidecarForExtension="""#, None),
            (r#"photoshop:SidecarForExtension="../../etc""#, None),
            (r#"photoshop:SidecarForExtension="CR2ANDMORE""#, None),
            ("photoshop:SidecarForExtension=", None),
            ("photoshop:SidecarForExtension=ä", None),
            ("SidecarForExtension", None),
            ("", None),
        ] {
            assert_eq!(beside(xmp.as_bytes()).as_deref(), expected, "{xmp}");
        }
        assert_eq!(beside(b"\xff\xfe photoshop:SidecarForExtension=\"ARW\"").as_deref(), Some("arw"));
    }
}
