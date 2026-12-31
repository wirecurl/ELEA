//! What the folders of a Google Takeout are: albums, the photos of a year, the archive, the trash. Their names are
//! in the language of the account.

use std::collections::BTreeMap;

/// The most missing archives that are named. More only a made-up name can miss.
const MAX_MISSING: usize = 1000;
/// The names of the folders that hold the photos of a year, `#` standing for it.
const YEARS: [&str; 26] = [
    "photos from #",
    "fotos von #",
    "fotos aus #",
    "photos de #",
    "photos du #",
    "fotos de #",
    "fotos del #",
    "foto del #",
    "foto dal #",
    "foto's uit #",
    "foto’s uit #",
    "zdjęcia z #",
    "zdjęcia z # r.",
    "foton från #",
    "bilder fra #",
    "billeder fra #",
    "kuvat vuodelta #",
    "fotky z roku #",
    "fotografie z roku #",
    "fényképek innen: #",
    "fotografii din #",
    "# fotoğrafları",
    "фото за # год",
    "фотографии за # год",
    "# 年の写真",
    "# 年的照片",
];
const ARCHIVE: [&str; 9] =
    ["archive", "archiv", "archivo", "archivio", "archief", "arquivo", "archiwum", "arkiv", "archives"];
const TRASH: [&str; 14] = [
    "trash",
    "bin",
    "papierkorb",
    "corbeille",
    "papelera",
    "cestino",
    "prullenbak",
    "lixeira",
    "lixo",
    "kosz",
    "papperskorgen",
    "papirkurv",
    "roskakori",
    "koš",
];
const LOCKED: [&str; 9] = [
    "locked folder",
    "gesperrter ordner",
    "dossier verrouillé",
    "carpeta privada",
    "cartella bloccata",
    "vergrendelde map",
    "pasta trancada",
    "folder zablokowany",
    "låst mapp",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Album,
    /// Everything of a year, or of a day in old exports.
    Dates,
    Archive,
    Trash,
    Locked,
    Unknown,
}

/// What a folder is, by its name and the title of the album it says it is.
pub fn purpose(directory: &str, title: Option<&str>) -> Purpose {
    let name = directory.rsplit('/').next().unwrap_or(directory).to_lowercase();
    let is = |names: &[&str], text: &str| names.contains(&text);
    let year = |text: &str| year_of(text).is_some_and(|template| is(&YEARS, &template));
    let title = title.map(str::to_lowercase);
    if year(&name) || title.as_deref().is_some_and(year) || is_day(&name) {
        return Purpose::Dates;
    }
    if title.is_some() {
        return Purpose::Album;
    }
    [(&ARCHIVE[..], Purpose::Archive), (&TRASH[..], Purpose::Trash), (&LOCKED[..], Purpose::Locked)]
        .into_iter()
        .find_map(|(names, purpose)| is(names, &name).then_some(purpose))
        .unwrap_or(Purpose::Unknown)
}

/// The name with `#` in place of the year in it.
fn year_of(name: &str) -> Option<String> {
    let start = name.char_indices().map(|(at, _)| at).find(|&at| {
        name.get(at..at + 4).is_some_and(|year| {
            (year.starts_with("19") || year.starts_with("20") || year.starts_with("18"))
                && year.bytes().all(|byte| byte.is_ascii_digit())
        })
    })?;
    Some(format!("{}#{}", &name[..start], &name[start + 4..]))
}

/// Old exports have a folder for each day, `2015-03-04` or `2015-03-04 #2`.
fn is_day(name: &str) -> bool {
    let date = name.split([' ', '#']).next().unwrap_or(name);
    let rest = &name[date.len()..];
    date.parse::<jiff::civil::Date>().is_ok()
        && date.len() == 10
        && rest.trim_start_matches([' ', '#']).bytes().all(|byte| byte.is_ascii_digit())
}

/// Which export an archive is a part of: the moment Google began it, which is in the name of each part, as in
/// `takeout-20260101T000000Z-1-001.zip`.
pub fn export_of(name: &str) -> Option<&str> {
    let name = name.rsplit('/').next().unwrap_or(name);
    let mut words = name.split(['-', '.', ' ']);
    let is_takeout = words.next()?.eq_ignore_ascii_case("takeout");
    words.next().filter(|moment| is_takeout && moment.parse::<jiff::Timestamp>().is_ok())
}

/// The names of the archives that are missing between those of `names`: `takeout-…-001.zip` and `-003.zip` lack the
/// second.
pub fn missing_parts<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    // The numbers of each export, with what follows the number.
    let mut exports: BTreeMap<&str, BTreeMap<u32, &str>> = BTreeMap::new();
    for name in names {
        let name = name.rsplit('/').next().unwrap_or(name);
        let Some((stem, extension)) = name.split_once('.') else { continue };
        // A browser calls the second download of a file `… (1)`.
        let stem = stem.split_once(" (").map_or(stem, |(stem, _)| stem);
        let Some((export, number)) = stem.rsplit_once('-') else { continue };
        if export.to_lowercase().starts_with("takeout")
            && number.len() == 3
            && let Ok(number) = number.parse()
        {
            exports.entry(export).or_default().insert(number, extension);
        }
    }
    exports
        .iter()
        .filter_map(|(export, parts)| parts.last_key_value().map(|(&last, extension)| (export, parts, last, extension)))
        .flat_map(|(export, parts, last, extension)| {
            (1..last)
                .filter(|number| !parts.contains_key(number))
                .map(move |number| format!("{export}-{number:03}.{extension}"))
        })
        .take(MAX_MISSING)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{MAX_MISSING, Purpose, export_of, missing_parts, purpose};

    #[test]
    fn folders_are_told_in_the_language_of_the_account() {
        for year in ["Photos from 2019", "Fotos von 2019", "Photos de 2004", "2019 年の写真", "Foto’s uit 1999"] {
            assert_eq!(purpose(&format!("Takeout/Google Photos/{year}"), None), Purpose::Dates, "{year}");
            assert_eq!(purpose(&format!("Takeout/Google Photos/{year}"), Some(year)), Purpose::Dates, "{year}");
        }
        assert_eq!(purpose("Takeout/Google Fotos/2015-03-04 #2", Some("Mittwoch")), Purpose::Dates);
        assert_eq!(purpose("Takeout/Google Fotos/Papierkorb", None), Purpose::Trash);
        assert_eq!(purpose("Takeout/Google Fotos/Archiv", None), Purpose::Archive);
        assert_eq!(purpose("Takeout/Google Photos/Locked Folder", None), Purpose::Locked);
        assert_eq!(purpose("Takeout/Google Fotos/Sonstiges", None), Purpose::Unknown);
    }

    #[test]
    fn albums_are_albums_whatever_they_are_called() {
        for title in ["Weihnachten 2019", "Archiv", "Papierkorb", "", "2019", "Fotos von Oma"] {
            assert_eq!(purpose(&format!("Takeout/Google Fotos/{title}"), Some(title)), Purpose::Album, "{title}");
        }
        assert_eq!(purpose("Takeout/Google Fotos/Urlaub(1)", Some("Urlaub")), Purpose::Album);
    }

    #[test]
    fn the_parts_of_an_export_have_the_moment_it_began_in_their_names() {
        let moment = Some("20260101T120000Z");
        for part in [
            "takeout-20260101T120000Z-001.zip",
            "takeout-20260101T120000Z-1-002.tgz",
            "Downloads/Takeout-20260101T120000Z-3-001 (1).zip",
        ] {
            assert_eq!(export_of(part), moment, "{part}");
        }
        for other in ["takeout-001.zip", "takeout-2019-001.zip", "Urlaub-20260101T120000Z-001.zip", "takeout.zip", ""] {
            assert_eq!(export_of(other), None, "{other}");
        }
    }

    #[test]
    fn missing_parts_are_the_gaps_between_the_numbers() {
        let missing = |names: &[&str]| missing_parts(names.iter().copied());
        let part = |number: u32| format!("takeout-20260101T000000Z-1-{number:03}.zip");
        assert_eq!(missing(&[&part(1), &part(4), &part(2)]), [part(3)]);
        assert_eq!(missing(&[&format!("Downloads/{}", part(2))]), [part(1)]);
        assert_eq!(missing(&["takeout-2019-001 (1).tgz", "takeout-2019-002.tgz"]), [""; 0]);
        let many: Vec<String> = (0..5000).map(|number| format!("takeout-{number}-999.zip")).collect();
        assert_eq!(missing_parts(many.iter().map(String::as_str)).len(), MAX_MISSING);
        assert_eq!(missing(&["Urlaub-003.zip", "a.jpg", "takeout.zip", "takeout-2019-03.zip"]), [""; 0]);
    }
}
