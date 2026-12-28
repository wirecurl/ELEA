//! Which file of a Takeout folder belongs to which, told by their names.
//!
//! Google describes `IMG_1.jpg` in `IMG_1.jpg.supplemental-metadata.json`, or `IMG_1.jpg.json` in older exports, and
//! cuts what stands before `.json` to 46 characters. The second file of a name is `IMG_1(1).jpg`, described in
//! `IMG_1.jpg(1).json` or `IMG_1.jpg.supplemental-metadata(1).json`. An edited version, `IMG_1-edited.jpg` in the
//! language of the account, and the video of a Live Photo have no description of their own.

use std::collections::HashMap;

/// What follows the name of the described file, as far as it fits.
const SUFFIX: &str = ".supplemental-metadata";
/// The least number of characters a cut name keeps. A shorter description that only begins like a file is another's.
const CUT: usize = 46;
/// The same when the title in the description agrees; how Google counts letters beyond ASCII is not known.
const CUT_AND_TITLED: usize = 36;
/// The most a cut name keeps, with some room for the same doubt.
const LONGEST_CUT: usize = 51;
/// How many files that share a name are told apart. Names may differ in case or extension only, and a hostile archive
/// may repeat one as often as it likes.
const NAMESAKES: usize = 16;

/// What Google appends to the name of an edited version.
const EDITED: [&str; 24] = [
    "-edited",
    "-bearbeitet",
    "-modifié",
    "-modifiée",
    "-ha editado",
    "-editado",
    "-editada",
    "-editat",
    "-modificato",
    "-modificata",
    "-bewerkt",
    "-edytowane",
    "-redigerad",
    "-redigeret",
    "-redigert",
    "-muokattu",
    "-upraveno",
    "-upravené",
    "-szerkesztett",
    "-düzenlendi",
    "-изменено",
    "-編集済み",
    "-已编辑",
    "-已編輯",
];

#[derive(Debug, Clone, Copy)]
pub struct Media<'a> {
    pub name: &'a str,
    pub video: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Description<'a> {
    pub name: &'a str,
    /// The title in it.
    pub title: Option<&'a str>,
}

/// What a photo or video belongs to, as positions in what [`relate`] was given.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Related {
    pub description: Option<usize>,
    pub part_of: Option<(usize, Part)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// An edited version of the other file.
    Edited,
    /// The moving part of the photo.
    Motion,
    /// What an `.xmp` file beside it says.
    Xmp,
}

/// Relates the photos and videos of one folder to its descriptions and to each other. Names are compared without
/// regard to case and must be normalised.
pub fn relate(media: &[Media<'_>], descriptions: &[Description<'_>]) -> Vec<Related> {
    let descriptions = Descriptions::of(descriptions);
    let names: Vec<Name> = media.iter().map(|media| Name::of(media.name)).collect();
    let own: Vec<Option<usize>> =
        names.iter().zip(media).map(|(name, media)| descriptions.of_media(name, media.name)).collect();
    let mut by_base: HashMap<(&str, u32, bool), Vec<usize>> = HashMap::new();
    for (index, name) in names.iter().enumerate() {
        if own[index].is_some() {
            for (base, number) in name.forms() {
                add(by_base.entry((base, number, media[index].video)).or_default(), index);
            }
        }
    }
    let described = |base: &str, number: u32, video: bool, extension: &str| {
        let fitting = by_base.get(&(base, number, video))?;
        fitting.iter().find(|&&index| names[index].extension == extension).or_else(|| fitting.first()).copied()
    };
    let photo_of = |name: &Name| {
        described(&name.whole(), 0, false, "")
            .or_else(|| name.forms().find_map(|(base, number)| described(base, number, false, "")))
    };
    names
        .iter()
        .zip(media)
        .enumerate()
        .map(|(index, (name, media))| {
            if own[index].is_some() {
                return Related { description: own[index], part_of: None };
            }
            for original in name.originals() {
                let found = original
                    .forms()
                    .find_map(|(base, number)| described(base, number, media.video, &original.extension));
                if let Some(found) = found {
                    return Related { description: own[found], part_of: Some((found, Part::Edited)) };
                }
                // The edited version of a Live Photo's video, or of a file that is not here.
                let description = descriptions
                    .of_media(&original, &original.whole())
                    .or_else(|| photo_of(&original).filter(|_| media.video).and_then(|photo| own[photo]));
                if description.is_some() {
                    return Related { description, part_of: None };
                }
            }
            match photo_of(name).filter(|_| media.video) {
                Some(photo) => Related { description: own[photo], part_of: Some((photo, Part::Motion)) },
                None => Related::default(),
            }
        })
        .collect()
}

fn add(namesakes: &mut Vec<usize>, index: usize) {
    if namesakes.len() < NAMESAKES {
        namesakes.push(index);
    }
}

/// A file name in lower case, taken apart: `img_1(2).jpg` is `img_1`, 2 and `jpg`.
#[derive(Debug, Clone)]
struct Name {
    /// Without the extension, with the number.
    stem: String,
    /// How much of the stem is before the number, and the number; 0 without one.
    base: usize,
    number: u32,
    extension: String,
}

impl Name {
    fn of(name: &str) -> Self {
        let name = name.to_lowercase();
        let (stem, extension) = match name.rsplit_once('.') {
            Some((stem, extension))
                if !stem.is_empty()
                    && (1..=5).contains(&extension.len())
                    && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()) =>
            {
                (stem.to_owned(), extension.to_owned())
            }
            _ => (name, String::new()),
        };
        Self::from_parts(stem, extension)
    }

    fn from_parts(stem: String, extension: String) -> Self {
        let (base, number) = split_number(&stem);
        Self { base: base.len(), number, stem, extension }
    }

    /// The ways to read the name: with the number as part of it, then with the number apart.
    fn forms(&self) -> impl Iterator<Item = (&str, u32)> {
        let apart = (self.number > 0).then(|| (&self.stem[..self.base], self.number));
        std::iter::once((self.stem.as_str(), 0)).chain(apart)
    }

    fn whole(&self) -> String {
        self.with_extension(&self.stem)
    }

    fn with_extension(&self, base: &str) -> String {
        if self.extension.is_empty() { base.to_owned() } else { format!("{base}.{}", self.extension) }
    }

    /// The names of the files this one may be the edited version of.
    fn originals(&self) -> impl Iterator<Item = Self> {
        let base = &self.stem[..self.base];
        let long = base.chars().count() >= CUT;
        let whole = EDITED.iter().filter_map(move |suffix| base.strip_suffix(suffix));
        // At the end of a name that was cut, the suffix may be as well.
        let cut = EDITED.iter().filter(move |_| long).flat_map(move |suffix| {
            let ends = suffix.char_indices().map(|(end, _)| end).skip(2);
            ends.filter_map(move |end| base.strip_suffix(&suffix[..end])).collect::<Vec<_>>()
        });
        whole.chain(cut).filter(|original| !original.is_empty()).map(|original| {
            let stem = if self.number > 0 { format!("{original}({})", self.number) } else { original.to_owned() };
            Self::from_parts(stem, self.extension.clone())
        })
    }
}

/// Takes a number like `(2)` off the end; 0 without one.
fn split_number(text: &str) -> (&str, u32) {
    let split = || {
        let (base, digits) = text.strip_suffix(')')?.rsplit_once('(')?;
        let number = (1..=5).contains(&digits.len()).then(|| digits.parse().ok())??;
        (number > 0 && !base.is_empty()).then_some((base, number))
    };
    split().unwrap_or((text, 0))
}

struct Descriptions<'a> {
    all: &'a [Description<'a>],
    /// By their name in lower case without `.json` and their number.
    by_key: HashMap<String, HashMap<u32, Vec<usize>>>,
}

impl<'a> Descriptions<'a> {
    fn of(all: &'a [Description<'a>]) -> Self {
        let mut by_key: HashMap<String, HashMap<u32, Vec<usize>>> = HashMap::new();
        for (index, description) in all.iter().enumerate() {
            let name = description.name.to_lowercase();
            let (key, number) = split_number(name.strip_suffix(".json").unwrap_or(&name));
            add(by_key.entry(key.to_owned()).or_default().entry(number).or_default(), index);
        }
        Self { all, by_key }
    }

    /// The description of the file called `written`.
    fn of_media(&self, name: &Name, written: &str) -> Option<usize> {
        let with_extension = name.forms().map(|(base, number)| (name.with_extension(base), number));
        let without = name.forms().map(|(base, number)| (base.to_owned(), number));
        // Of a name that is cut, an edited version has the same name as the original but for its number.
        let base = &name.stem[..name.base];
        let numbered_by_cut = (name.number > 0 && base.chars().count() >= CUT).then(|| (name.with_extension(base), 0));
        with_extension
            .chain(without)
            .chain(numbered_by_cut)
            .find_map(|(described, number)| self.find(&described, number, written))
    }

    fn find(&self, described: &str, number: u32, written: &str) -> Option<usize> {
        let longest = format!("{described}{SUFFIX}");
        for end in (described.len()..=longest.len()).rev() {
            if let Some(found) = self.numbered(&longest[..end], number, written, |_| true) {
                return Some(found);
            }
        }
        let cuts = described.char_indices().enumerate().take(LONGEST_CUT + 1).skip(CUT_AND_TITLED);
        cuts.collect::<Vec<_>>().into_iter().rev().find_map(|(characters, (end, _))| {
            self.numbered(&described[..end], number, written, |description| match description.title {
                Some(title) => begins_like(title, described),
                None => characters >= CUT,
            })
        })
    }

    fn numbered(
        &self,
        key: &str,
        number: u32,
        written: &str,
        fits: impl Fn(&Description<'_>) -> bool,
    ) -> Option<usize> {
        let candidates = self.by_key.get(key)?.get(&number)?.iter().copied();
        // On names that differ in case only, the one written the same.
        candidates.filter(|&index| fits(&self.all[index])).max_by_key(|&index| {
            let description = &self.all[index];
            (description.title == Some(written), common(description.name, written), std::cmp::Reverse(index))
        })
    }
}

/// How many characters two names begin with in common.
fn common(one: &str, other: &str) -> usize {
    one.chars().zip(other.chars()).take_while(|(one, other)| one == other).count()
}

/// Whether a title is that of the file called `name`, in lower case, as far as both go; Google writes `_` for
/// characters a file name cannot have.
fn begins_like(title: &str, name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    title
        .chars()
        .flat_map(char::to_lowercase)
        .zip(split_number(stem).0.chars())
        .all(|(title, name)| title == name || name == '_')
}

#[cfg(test)]
mod tests {
    use super::{Description, Media, Part, Related, relate};

    fn media(name: &str) -> Media<'_> {
        let lower = name.to_lowercase();
        Media { name, video: [".mp4", ".mov", ".mp"].iter().any(|end| lower.ends_with(end)) }
    }

    /// The names of a file, of its description and of the file it is a part of.
    type Told = (String, String, Option<(String, Part)>);

    fn related(files: &[&str]) -> Vec<Told> {
        titled(&files.iter().map(|&name| (name, None)).collect::<Vec<_>>())
    }

    fn titled(files: &[(&str, Option<&str>)]) -> Vec<Told> {
        let (json, others): (Vec<_>, Vec<_>) = files.iter().partition(|(name, _)| name.contains(".json"));
        let descriptions: Vec<_> = json.iter().map(|&(name, title)| Description { name, title }).collect();
        let found: Vec<_> = others.iter().map(|&(name, _)| media(name)).collect();
        relate(&found, &descriptions)
            .into_iter()
            .zip(&found)
            .map(|(Related { description, part_of }, media)| {
                (
                    media.name.to_owned(),
                    description.map_or_else(String::new, |index| descriptions[index].name.to_owned()),
                    part_of.map(|(index, part)| (found[index].name.to_owned(), part)),
                )
            })
            .collect()
    }

    /// Expects that `file` alone is described by `json`.
    fn describes(json: &str, file: &str) {
        assert_eq!(related(&[json, file]), [(file.to_owned(), json.to_owned(), None)]);
    }

    fn strange(json: &str, file: &str) {
        assert_eq!(related(&[json, file]), [(file.to_owned(), String::new(), None)], "{json}");
    }

    #[test]
    fn descriptions_are_found_in_all_forms_of_their_names() {
        describes("IMG_1.jpg.json", "IMG_1.jpg");
        let whole = "IMG_1.jpg.supplemental-metadata";
        for end in "IMG_1.jpg".len()..=whole.len() {
            describes(&format!("{}.json", &whole[..end]), "IMG_1.jpg");
        }
        // Without an extension on either side.
        describes("IMG_1.json", "IMG_1.jpg");
        describes("IMG_1.supplemental-metadata.json", "IMG_1");
        describes("IMG_1.JPG.json", "img_1.jpg");
        describes("Größe.jpg.supplemental-me.json", "Größe.jpg");
        strange("IMG_1.jpg.json", "IMG_10.jpg");
        strange("IMG_1.jpg.json", "IMG_1.png");
        strange("IMG_10.jpg.json", "IMG_1.jpg");
    }

    #[test]
    fn long_names_are_cut_at_the_end() {
        let long = "Screenshot_2019-07-01-12-00-00-com.example.browser.app";
        let file = format!("{}.png", &long[..47]);
        describes(&format!("{}.json", &long[..46]), &file);
        describes(
            "original_d5a5b2cf-9a3e-4d0f-8a77-3f2a_IMG_1.jp.json",
            "original_d5a5b2cf-9a3e-4d0f-8a77-3f2a_IMG_1.jpg",
        );
        describes(&format!("{}(1).json", &long[..46]), &format!("{}(1).png", &long[..47]));
        // A shorter name is not cut, so it is another's.
        strange("IMG_2019.json", "IMG_20190701.jpg");
        let near = format!("{}.json", &long[..40]);
        assert_eq!(titled(&[(&near, None), (&file, None)])[0].1, "");
        assert_eq!(titled(&[(&near, Some(long)), (&file, None)])[0].1, near);
        assert_eq!(titled(&[(&near, Some("Screenshot_2019-07-01-13-00")), (&file, None)])[0].1, "");
    }

    #[test]
    fn numbers_stand_in_different_places() {
        describes("IMG_1.jpg(1).json", "IMG_1(1).jpg");
        describes("IMG_1.jpg.supplemental-metadata(1).json", "IMG_1(1).jpg");
        describes("IMG_1.jpg.suppl(12).json", "IMG_1(12).jpg");
        describes("IMG_1(1).jpg.json", "IMG_1(1).jpg");
        describes("IMG_1(1).json", "IMG_1(1)");
        strange("IMG_1.jpg.json", "IMG_1(1).jpg");
        strange("IMG_1.jpg(2).json", "IMG_1(1).jpg");

        let both = related(&["IMG_1.jpg.json", "IMG_1.jpg(1).json", "IMG_1.jpg", "IMG_1(1).jpg"]);
        assert_eq!(
            both.iter().map(|found| found.1.as_str()).collect::<Vec<_>>(),
            ["IMG_1.jpg.json", "IMG_1.jpg(1).json"]
        );
    }

    #[test]
    fn edited_versions_follow_their_original_in_every_language() {
        for suffix in ["-edited", "-bearbeitet", "-modifié", "-ha editado", "-編集済み", "-EDITED"] {
            let edited = format!("IMG_1{suffix}.jpg");
            let found = related(&[&edited, "IMG_1.jpg.supplemental-metadata.json", "IMG_1.jpg"]);
            let part = Some(("IMG_1.jpg".to_owned(), Part::Edited));
            assert_eq!(found[0], (edited, "IMG_1.jpg.supplemental-metadata.json".to_owned(), part));
        }
        let numbered =
            related(&["IMG_1-edited(1).jpg", "IMG_1.jpg(1).json", "IMG_1(1).jpg", "IMG_1.jpg.json", "IMG_1.jpg"]);
        assert_eq!(numbered[0].2, Some(("IMG_1(1).jpg".to_owned(), Part::Edited)));
        let converted = related(&["IMG_1-edited.jpg", "IMG_1.HEIC.json", "IMG_1.HEIC"]);
        assert_eq!(converted[0].2, Some(("IMG_1.HEIC".to_owned(), Part::Edited)));
        // The original is in no part that is here.
        let alone = related(&["IMG_1-edited.jpg", "IMG_1.jpg.json"]);
        assert_eq!((alone[0].1.as_str(), &alone[0].2), ("IMG_1.jpg.json", &None));
        // Somebody called their photo so.
        let own = related(&["IMG_1-edited.jpg", "IMG_1-edited.jpg.json", "IMG_1.jpg.json", "IMG_1.jpg"]);
        assert_eq!((own[0].1.as_str(), &own[0].2), ("IMG_1-edited.jpg.json", &None));
        // Without Google's data nothing says that the two belong together.
        assert_eq!(related(&["IMG_1-edited.jpg", "IMG_1.jpg"])[0].2, None);
    }

    #[test]
    fn the_suffix_of_an_edited_version_is_cut_as_well() {
        let base = "a".repeat(44);
        let edited = format!("{base}-ed.jpg");
        let original = format!("{base}.jpg");
        let json = format!("{base}.j.json");
        let found = related(&[&edited, &json, &original]);
        assert_eq!(found[0], (edited, json, Some((original, Part::Edited))));
        assert_eq!(related(&["short-ed.jpg", "short.jpg.json", "short.jpg"])[0].2, None);
    }

    #[test]
    fn the_video_of_a_live_or_motion_photo_follows_the_photo() {
        for (photo, video) in
            [("IMG_1.HEIC", "IMG_1.MP4"), ("IMG_1(1).HEIC", "IMG_1(1).MP4"), ("PXL_2023.MP.jpg", "PXL_2023.MP")]
        {
            let json = format!("{photo}.supplemental-metadata.json");
            let found = related(&[video, &json, photo]);
            assert_eq!(found[0], (video.to_owned(), json, Some((photo.to_owned(), Part::Motion))));
        }
        let own = related(&["IMG_1.MP4", "IMG_1.MP4.json", "IMG_1.JPG", "IMG_1.JPG.json"]);
        assert_eq!(own[0], ("IMG_1.MP4".to_owned(), "IMG_1.MP4.json".to_owned(), None));
        assert_eq!(related(&["IMG_1.MP4", "IMG_1.HEIC"])[0].2, None);
        let edited = related(&["IMG_1-edited.MP4", "IMG_1.MP4", "IMG_1.HEIC", "IMG_1.HEIC.json"]);
        assert_eq!((edited[0].1.as_str(), &edited[0].2), ("IMG_1.HEIC.json", &None));
    }

    #[test]
    fn a_name_repeated_without_end_is_related_in_no_time() {
        const MANY: usize = 100_000;
        let json = vec![Description { name: "a.jpg.json", title: None }; MANY];
        let mut files = vec![media("a.jpg"); MANY];
        files.extend(vec![media("a-edited.jpg"); MANY]);
        // Comparing each with each would take hours.
        let related = relate(&files, &json);
        assert_eq!(related[MANY - 1], Related { description: Some(0), part_of: None });
        assert_eq!(related[2 * MANY - 1], Related { description: Some(0), part_of: Some((0, Part::Edited)) });
    }
}
