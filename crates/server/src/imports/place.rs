//! Where a file of an import is, from the path it has in its archive or below the folder the user picked. The path
//! only names the file; nothing is ever opened by it.

use icu_normalizer::ComposingNormalizerBorrowed;

/// The longest path that is looked at, in bytes; no system can write a longer one.
const MAX_GIVEN: usize = 4096;
/// The longest path that is kept, in bytes.
const MAX_PATH: usize = 1024;
/// The longest file name, in bytes; no common file system allows more.
const MAX_NAME: usize = 255;
/// Files that computers and NAS boxes leave behind, and folders of them.
const LITTER: [&str; 9] = [
    "__macosx",
    "@eadir",
    "#recycle",
    "$recycle.bin",
    "system volume information",
    "lost+found",
    "thumbs.db",
    "desktop.ini",
    "ehthumbs.db",
];
/// The folder every archive of a Google Takeout begins with.
pub const TAKEOUT: &str = "Takeout";

/// Whether a folder is one of a Google Takeout.
pub fn is_takeout(directory: &str) -> bool {
    directory.strip_prefix(TAKEOUT).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    At(Location),
    /// The path leads out of the archive, or nowhere.
    Outside,
    /// Nothing anybody would miss.
    Litter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// The path as it is shown.
    pub path: String,
    /// The folder, the same for the files of one folder in all parts of a Takeout.
    pub directory: String,
    pub name: String,
}

/// Whether a file or folder of this name is passed over.
pub fn is_litter(name: &str) -> bool {
    name.starts_with('.') || LITTER.contains(&name.to_lowercase().as_str())
}

/// Takes apart `path`, which is in the archive called `archive` or, without one, below what the user picked.
pub fn locate(path: &str, archive: Option<&str>) -> Place {
    if path.len() > MAX_GIVEN {
        return Place::Outside;
    }
    let path: String =
        ComposingNormalizerBorrowed::new_nfc().normalize(path).chars().filter(|c| !c.is_control()).collect();
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".").collect();
    if parts.contains(&"..") {
        return Place::Outside;
    }
    let Some((&name, folders)) = parts.split_last() else {
        return Place::Outside;
    };
    if parts.iter().any(|part| is_litter(part)) {
        return Place::Litter;
    }
    let directory = match (folders.iter().position(|part| *part == TAKEOUT), archive) {
        (Some(takeout), _) => folders[takeout..].join("/"),
        (None, Some(archive)) => {
            let archive = archive.rsplit('/').next().unwrap_or(archive);
            let title = archive.rsplit_once('.').map_or(archive, |(title, _)| title.trim_end_matches(".tar"));
            // Many tools put a folder into an archive of the same name.
            let folders = folders.strip_prefix(&[title]).unwrap_or(folders);
            [&[title], folders].concat().join("/")
        }
        (None, None) => folders.join("/"),
    };
    Place::At(Location {
        path: cut(&parts.join("/"), MAX_PATH).to_owned(),
        directory: cut(&directory, MAX_PATH).to_owned(),
        name: cut(name, MAX_NAME).to_owned(),
    })
}

/// A path that is refused, as it is shown.
pub fn shown(path: &str) -> String {
    let path: String = path.chars().filter(|c| !c.is_control()).collect();
    cut(&path, MAX_PATH).to_owned()
}

fn cut(text: &str, bytes: usize) -> &str {
    let end = (0..=bytes.min(text.len())).rev().find(|&end| text.is_char_boundary(end));
    &text[..end.unwrap_or(0)]
}

#[cfg(test)]
mod tests {
    use super::{Location, Place, locate};

    fn at(path: &str, directory: &str, name: &str) -> Place {
        Place::At(Location { path: path.to_owned(), directory: directory.to_owned(), name: name.to_owned() })
    }

    #[test]
    fn folders_of_a_takeout_are_the_same_in_all_its_parts() {
        let expected = |path| at(path, "Takeout/Google Fotos/Fotos von 2019", "a.jpg");
        let inside = "Takeout/Google Fotos/Fotos von 2019/a.jpg";
        assert_eq!(locate(inside, Some("takeout-001.zip")), expected(inside));
        assert_eq!(locate(inside, Some("takeout-002.zip")), expected(inside));
        let unpacked = "Downloads/takeout-002/Takeout/Google Fotos/Fotos von 2019/a.jpg";
        assert_eq!(locate(unpacked, None), expected(unpacked));
    }

    #[test]
    fn folders_of_other_archives_are_kept_apart_by_the_archive() {
        assert_eq!(locate("DCIM/a.jpg", Some("Disk/Old.zip")), at("DCIM/a.jpg", "Old/DCIM", "a.jpg"));
        assert_eq!(locate("a.jpg", Some("Urlaub 2019.tar.gz")), at("a.jpg", "Urlaub 2019", "a.jpg"));
        assert_eq!(locate("Urlaub/a.jpg", Some("Urlaub.zip")), at("Urlaub/a.jpg", "Urlaub", "a.jpg"));
        assert_eq!(locate("a.jpg", None), at("a.jpg", "", "a.jpg"));
        assert_eq!(locate("Urlaub\\Tag 1\\a.jpg", None), at("Urlaub/Tag 1/a.jpg", "Urlaub/Tag 1", "a.jpg"));
    }

    #[test]
    fn paths_lead_nowhere_else() {
        let endless = "a/".repeat(5000);
        for path in ["../a.jpg", "a/../../b.jpg", "..\\..\\a.jpg", "", "/", ".", &endless] {
            assert_eq!(locate(path, None), Place::Outside, "{path:?}");
        }
        assert_eq!(locate("/etc/a.jpg", None), at("etc/a.jpg", "etc", "a.jpg"));
    }

    #[test]
    fn names_are_composed_and_cut_and_litter_is_passed() {
        assert_eq!(locate("Gro\u{308}\u{df}e.jpg", None), at("Gr\u{f6}\u{df}e.jpg", "", "Gr\u{f6}\u{df}e.jpg"));
        assert_eq!(locate("a\n\0b.jpg", None), at("ab.jpg", "", "ab.jpg"));
        let Place::At(long) = locate(&format!("{}/a.jpg", "ä".repeat(2000)), None) else { panic!("a place") };
        assert_eq!((long.directory.len(), long.path.len(), long.name.as_str()), (1024, 1024, "a.jpg"));
        let Place::At(long) = locate(&format!("a/{}.jpg", "ä".repeat(2000)), None) else { panic!("a place") };
        assert_eq!((long.directory.as_str(), long.name), ("a", "ä".repeat(127)));
        for path in ["__MACOSX/._a.jpg", "a/.DS_Store", "photos/@eaDir/a.jpg", "Thumbs.db", ".trash/a.jpg"] {
            assert_eq!(locate(path, None), Place::Litter, "{path}");
        }
    }
}
