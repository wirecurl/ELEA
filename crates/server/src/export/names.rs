//! File names in an export: taken from the original names, safe on every common file system.

use std::collections::HashSet;

use elea_media::CopyFormat;

/// The longest name the export writes, in bytes, leaving room for a ` (n)` and `.edited.jpg` or `.json` within the usual
/// 255.
const MAX_NAME: usize = 200;
/// The longest extension that is kept as one.
const MAX_EXTENSION: usize = 16;
/// Names Windows reserves for devices, with or without an extension.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// A file name split into stem and extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub stem: String,
    pub extension: Option<String>,
}

impl Name {
    /// The name with ` (n)` before the extension for `n` above 1.
    pub fn numbered(&self, n: u32) -> String {
        let stem = if n > 1 { format!("{} ({n})", self.stem) } else { self.stem.clone() };
        match &self.extension {
            Some(extension) => format!("{stem}.{extension}"),
            None => stem,
        }
    }

    /// The first of its [`numbered`](Self::numbered) names that is not `taken`, whatever the case, and takes it.
    pub fn unique(&self, taken: &mut HashSet<String>) -> String {
        let mut n = 1;
        loop {
            let name = self.numbered(n);
            if taken.insert(name.to_lowercase()) {
                return name;
            }
            n += 1;
        }
    }

    /// The same name with `-<tag>` after the stem, of which a long one gives way.
    pub fn tagged(&self, tag: &str) -> Self {
        let tag = format!("-{tag}");
        let stem = cut(&self.stem, tag.len(), self.extension.as_deref());
        Self { stem: stem + &tag, extension: self.extension.clone() }
    }
}

/// The last path component of `name` made safe: no control characters, none of `<>:"/\|?*`, no leading dot, no
/// trailing dot or space, no device name, at most [`MAX_NAME`] bytes. `None` when nothing is left.
pub fn sanitize(name: &str) -> Option<Name> {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = last
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']);
    let cleaned = match cleaned.strip_prefix('.') {
        Some(rest) => format!("_{rest}"),
        None => cleaned.to_owned(),
    };
    if cleaned.is_empty() {
        return None;
    }
    let (stem, extension) = split(&cleaned);
    let base = stem.split('.').next().unwrap_or(stem).to_ascii_lowercase();
    let stem = if RESERVED.contains(&base.as_str()) { format!("_{stem}") } else { stem.to_owned() };
    Some(Name { stem: cut(&stem, 0, extension), extension: extension.map(str::to_owned) })
}

/// The stem and the extension of a file name.
fn split(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((stem, extension))
            if !stem.is_empty()
                && !extension.is_empty()
                && extension.len() <= MAX_EXTENSION
                && extension.bytes().all(|b| b.is_ascii_alphanumeric()) =>
        {
            (stem, Some(extension))
        }
        _ => (name, None),
    }
}

/// What the picture of an edit is called beside the file `name`: `IMG_0001.edited.jpg` beside `IMG_0001.HEIC`.
pub fn edited(name: &str) -> String {
    format!("{}.edited.jpg", split(name).0)
}

/// Like [`edited`] for the part a trimmed video shows: `IMG_0002.trimmed.mp4` beside `IMG_0002.MOV`.
pub fn trimmed(name: &str, format: CopyFormat) -> String {
    format!("{}.trimmed.{}", split(name).0, format.extension())
}

/// The extension for a media type the file has no name for.
pub fn extension_for(mime_type: Option<&str>) -> String {
    let known = match mime_type {
        Some("image/jpeg") => "jpg",
        Some("image/heic") => "heic",
        Some("image/heif") => "heif",
        Some("image/png") => "png",
        Some("image/avif") => "avif",
        Some("image/webp") => "webp",
        Some("image/gif") => "gif",
        Some("image/tiff") => "tif",
        Some("video/quicktime") => "mov",
        Some("video/mp4") => "mp4",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    mime_type
        .and_then(|mime_type| mime_type.split_once('/'))
        .and_then(|(_, subtype)| subtype.rsplit('-').next())
        .filter(|subtype| {
            !subtype.is_empty() && subtype.len() <= MAX_EXTENSION && subtype.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map_or_else(|| "bin".to_owned(), str::to_owned)
}

/// Whether a name read back from the manifest is one the export could have written: a plain name in the target's
/// directories, nothing that leads elsewhere.
pub fn is_safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.ends_with(['.', ' '])
        && !name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | '<' | '>' | ':' | '"' | '|' | '?' | '*'))
}

/// `stem` cut at a character boundary so that it, `added` more bytes and the extension fit [`MAX_NAME`].
fn cut(stem: &str, added: usize, extension: Option<&str>) -> String {
    let room = MAX_NAME.saturating_sub(added + extension.map_or(0, |extension| extension.len() + 1));
    let mut end = stem.len().min(room);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    stem[..end].trim_end_matches(['.', ' ']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{MAX_NAME, Name, edited, extension_for, is_safe, sanitize};

    fn safe(name: &str) -> Option<String> {
        sanitize(name).map(|name| name.numbered(1))
    }

    #[test]
    fn keeps_ordinary_names() {
        assert_eq!(safe("IMG_0001.HEIC").as_deref(), Some("IMG_0001.HEIC"));
        assert_eq!(safe("Urlaub am Meer.jpg").as_deref(), Some("Urlaub am Meer.jpg"));
        assert_eq!(safe("Größe ✓.mov").as_deref(), Some("Größe ✓.mov"));
        assert_eq!(safe("archive.tar.gz").as_deref(), Some("archive.tar.gz"));
        assert_eq!(safe("README").as_deref(), Some("README"));
    }

    #[test]
    fn the_picture_of_an_edit_is_called_like_its_photo() {
        for (name, expected) in [
            ("IMG_0001.HEIC", "IMG_0001.edited.jpg"),
            ("IMG_0001 (2).JPG", "IMG_0001 (2).edited.jpg"),
            ("archive.tar.gz", "archive.tar.edited.jpg"),
            ("README", "README.edited.jpg"),
            ("Mr. and Mrs. Smith", "Mr. and Mrs. Smith.edited.jpg"),
        ] {
            assert_eq!(edited(name), expected);
        }
        let longest = sanitize(&"ö".repeat(300)).expect("a name").numbered(u32::MAX);
        assert!(is_safe(&edited(&longest)));
    }

    #[test]
    fn makes_odd_names_safe() {
        for (name, expected) in [
            ("../../etc/passwd", Some("passwd")),
            ("DCIM\\100APPLE\\IMG_1.JPG", Some("IMG_1.JPG")),
            ("..", None),
            (".", None),
            ("", None),
            ("   ", None),
            ("...", None),
            ("\u{7}\u{1b}", None),
            ("a\u{0}b\nc\u{7f}.jpg", Some("abc.jpg")),
            (".hidden.jpg", Some("_hidden.jpg")),
            ("what?:<is>*\"this\"|.jpg", Some("what___is___this__.jpg")),
            ("name. ", Some("name")),
            ("photo.jpg.", Some("photo.jpg")),
            ("CON.jpg", Some("_CON.jpg")),
            ("nul", Some("_nul")),
            ("com1.tar.gz", Some("_com1.tar.gz")),
            ("console.jpg", Some("console.jpg")),
            ("a.this-is-no-extension", Some("a.this-is-no-extension")),
        ] {
            assert_eq!(safe(name).as_deref(), expected, "{name:?}");
        }
    }

    #[test]
    fn cuts_long_names_at_a_character_boundary_and_keeps_the_extension() {
        let long = format!("{}.jpeg", "ä".repeat(300));

        let name = safe(&long).expect("a name");

        assert!(name.len() <= MAX_NAME, "{} bytes", name.len());
        assert!(name.ends_with("ä.jpeg"));
        assert_eq!(safe(&"x".repeat(500)).map(|name| name.len()), Some(MAX_NAME));
    }

    #[test]
    fn numbers_and_tags_go_before_the_extension() {
        let name = Name { stem: "IMG_1".to_owned(), extension: Some("HEIC".to_owned()) };

        assert_eq!(name.numbered(1), "IMG_1.HEIC");
        assert_eq!(name.numbered(2), "IMG_1 (2).HEIC");
        assert_eq!(name.tagged("full_size_photo").numbered(3), "IMG_1-full_size_photo (3).HEIC");
        assert_eq!(Name { stem: "README".to_owned(), extension: None }.numbered(2), "README (2)");
    }

    #[test]
    fn a_long_name_gives_way_to_its_tag() {
        for letter in ["x", "ä"] {
            let long = sanitize(&format!("{}.jpeg", letter.repeat(300))).expect("a name");

            let (one, other) = (long.tagged("2048").numbered(1), long.tagged("photo-2").numbered(1));

            assert!(one.ends_with(&format!("{letter}-2048.jpeg")), "{one}");
            assert!(other.ends_with(&format!("{letter}-photo-2.jpeg")), "{other}");
            assert!(one.len() <= MAX_NAME && other.len() <= MAX_NAME);
        }
    }

    #[test]
    fn extensions_come_from_the_media_type() {
        assert_eq!(extension_for(Some("image/jpeg")), "jpg");
        assert_eq!(extension_for(Some("video/quicktime")), "mov");
        assert_eq!(extension_for(Some("image/x-fujifilm-raf")), "raf");
        assert_eq!(extension_for(Some("image/x-canon-cr3")), "cr3");
        assert_eq!(extension_for(Some("application/vnd.apple+xml")), "bin");
        assert_eq!(extension_for(Some("weird")), "bin");
        assert_eq!(extension_for(None), "bin");
    }

    #[test]
    fn only_names_the_export_writes_are_safe_in_a_manifest() {
        for name in ["IMG_1.HEIC", "IMG_1 (2).HEIC", "IMG_1.HEIC.json", "Größe ✓.mov"] {
            assert!(is_safe(name), "{name}");
        }
        for name in
            ["../x.jpg", "a/b.jpg", "a\\b.jpg", ".elea-export.json", "", "x\n.jpg", "..", "x.", &"x".repeat(256)]
        {
            assert!(!is_safe(name), "{name:?}");
        }
    }
}
