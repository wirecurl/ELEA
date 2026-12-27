//! Geocoding without the network: the populated place nearest to a position and the places of a name, from an extract
//! of GeoNames embedded in the binary.
//!
//! `data/places.bin` is written by `scripts/places-dataset.py`. All numbers are little-endian:
//! - `ELEAPLC3`, then the version: a length byte and UTF-8;
//! - the regions: a `u16` count, then each with its country's ISO code in two ASCII letters, a length byte and its
//!   UTF-8 name, which is empty for the places of a country that have no region, and its German name in the same way,
//!   which is empty when it has none of its own;
//! - the cells of 1° by 1°, numbered `(floor(latitude) + 90) * 360 + floor(longitude) + 180`: a `u32` count, then
//!   each as its `u16` number and the `u16` count of its places, in ascending order;
//! - the places in the order of their cells: a `u32` count, then each with its `u32` GeoNames id, its latitude and
//!   longitude within the cell as `u16` in 1/65535 degree, its `u16` region, ten times the binary logarithm of its
//!   population plus one as a byte, a length byte and its UTF-8 name; then a byte with the number of its other German
//!   and English names, also former ones, plus 128 when the first of them is what it is called in German, and each as a
//!   length byte and UTF-8.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::fmt;
use std::sync::{LazyLock, OnceLock};

use crate::folding::folded;

const MAGIC: &[u8] = b"ELEAPLC3";
/// Set in the number of a place's other names when it has a German one of its own.
const GERMAN: u8 = 0x80;
const COLUMNS: usize = 360;
const CELLS: usize = 180 * COLUMNS;
/// The mean radius of the earth in metres.
const EARTH_RADIUS: f64 = 6_371_008.8;
/// Farther than this from every place, a position has none, as at sea or in the wilderness.
pub const MAX_DISTANCE: f64 = 25_000.0;
/// The most places [`Gazetteer::search`] finds.
pub const MAX_FOUND: usize = 20;

static EMBEDDED: LazyLock<Gazetteer> = LazyLock::new(|| {
    #[expect(clippy::expect_used, reason = "the file is part of the build, and a test parses it")]
    Gazetteer::parse(include_bytes!("../data/places.bin")).expect("the embedded places are valid")
});

/// The places embedded in the server, parsed on first use.
pub fn embedded() -> &'static Gazetteer {
    &EMBEDDED
}

/// A populated place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The GeoNames id.
    pub id: u32,
    pub city: &'static str,
    /// The first-level division of the country, such as a state or province.
    pub region: Option<&'static str>,
    /// What city and region are called in German, when one of them has another name there.
    pub german: Option<(&'static str, Option<&'static str>)>,
    /// The ISO 3166-1 alpha-2 code; GeoNames adds `XK` for Kosovo.
    pub country: &'static str,
    pub latitude: f64,
    pub longitude: f64,
}

/// The places of the dataset, indexed by cell. The names stay in the file's bytes.
pub struct Gazetteer {
    bytes: &'static [u8],
    version: &'static str,
    regions: Vec<Region>,
    /// Where each cell's places start in `places`, and their end after the last cell.
    cells: Vec<u32>,
    /// Where each place starts in `bytes`.
    places: Vec<u32>,
    /// Every name in the order of its [`folded`] form, made by the first search.
    names: OnceLock<Vec<Name>>,
}

struct Region {
    country: &'static str,
    /// Empty for the places without a region.
    name: &'static str,
    /// Empty when it is the same.
    german: &'static str,
}

impl Region {
    /// Whether one of its names begins with `start`, which is [`folded`].
    fn begins(&self, start: &str) -> bool {
        [self.name, self.german].iter().any(|name| !name.is_empty() && folded(name).starts_with(start))
    }
}

/// One of the names of a place.
#[derive(Debug, Clone, Copy)]
struct Name {
    cell: u16,
    place: u32,
    /// 0 is the place's own, the others follow.
    number: u8,
}

impl fmt::Debug for Gazetteer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gazetteer")
            .field("version", &self.version)
            .field("places", &self.places.len())
            .finish_non_exhaustive()
    }
}

/// The dataset is not in the format this server reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Invalid(&'static str);

impl fmt::Display for Invalid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid places dataset: {}", self.0)
    }
}

impl std::error::Error for Invalid {}

impl Gazetteer {
    pub fn parse(bytes: &'static [u8]) -> Result<Self, Invalid> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(MAGIC.len())? != MAGIC {
            return Err(Invalid("not a places dataset"));
        }
        let length = reader.u8()?;
        let version = reader.text(length)?;
        let mut regions = Vec::with_capacity(usize::from(reader.u16()?));
        for _ in 0..regions.capacity() {
            let country = reader.text(2)?;
            if !country.bytes().all(|byte| byte.is_ascii_uppercase()) {
                return Err(Invalid("a country code is not two capital letters"));
            }
            let length = reader.u8()?;
            let name = reader.text(length)?;
            let length = reader.u8()?;
            regions.push(Region { country, name, german: reader.text(length)? });
        }
        let mut counts = vec![0_u32; CELLS];
        let mut previous = None;
        for _ in 0..reader.u32()? {
            let cell = usize::from(reader.u16()?);
            if cell >= CELLS || previous.is_some_and(|previous| cell <= previous) {
                return Err(Invalid("the cells are out of order"));
            }
            counts[cell] = u32::from(reader.u16()?);
            previous = Some(cell);
        }
        let mut cells = Vec::with_capacity(CELLS + 1);
        let mut start = 0_u32;
        for count in counts {
            cells.push(start);
            start += count;
        }
        cells.push(start);
        let count = reader.u32()?;
        if count != start {
            return Err(Invalid("the cells do not count the places"));
        }
        let mut places = Vec::with_capacity(usize::try_from(count).map_err(|_| Invalid("too many places"))?);
        for _ in 0..count {
            places.push(u32::try_from(reader.at).map_err(|_| Invalid("the file is too large"))?);
            reader.take(8)?;
            if usize::from(reader.u16()?) >= regions.len() {
                return Err(Invalid("a place names an unknown region"));
            }
            reader.u8()?;
            let length = reader.u8()?;
            reader.text(length)?;
            let others = reader.u8()?;
            if others == GERMAN {
                return Err(Invalid("a German name is missing"));
            }
            for _ in 0..others & !GERMAN {
                let length = reader.u8()?;
                reader.text(length)?;
            }
        }
        if reader.at != bytes.len() {
            return Err(Invalid("bytes follow the last place"));
        }
        Ok(Self { bytes, version, regions, cells, places, names: OnceLock::new() })
    }

    /// The source and date of the dataset, such as `GeoNames 2026-12-22`.
    pub fn version(&self) -> &'static str {
        self.version
    }

    /// The place nearest to the position in WGS 84 degrees, unless every place is more than [`MAX_DISTANCE`] away;
    /// of places at the same distance, the one with the lowest id.
    pub fn nearest(&self, latitude: f64, longitude: f64) -> Option<Place> {
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            return None;
        }
        let radius = MAX_DISTANCE / EARTH_RADIUS;
        let (south, north) = (latitude - radius.to_degrees(), latitude + radius.to_degrees());
        // The longitudes within reach, from the bounding box of a circle on the sphere; all of them near a pole.
        let reach = radius.sin() / latitude.to_radians().cos();
        let columns = if south <= -90.0 || north >= 90.0 || reach >= 1.0 {
            (0, COLUMNS - 1)
        } else {
            let span = reach.asin().to_degrees();
            (column(longitude - span), column(longitude + span))
        };
        let mut best: Option<(f64, Place)> = None;
        for row in row(south)..=row(north) {
            let mut column = columns.0;
            loop {
                let cell = row * COLUMNS + column;
                for index in self.cells[cell]..self.cells[cell + 1] {
                    let place = self.place(cell, index as usize);
                    let distance = distance(latitude, longitude, place.latitude, place.longitude);
                    if best.is_none_or(|(nearest, found)| (distance, place.id) < (nearest, found.id)) {
                        best = Some((distance, place));
                    }
                }
                if column == columns.1 {
                    break;
                }
                column = (column + 1) % COLUMNS;
            }
        }
        best.filter(|(distance, _)| *distance <= MAX_DISTANCE).map(|(_, place)| place)
    }

    /// Up to [`MAX_FOUND`] places with a name that begins with `query`, whatever its case and accents: those with exactly
    /// that name first, then the most populous, then the most populous of the regions that begin so. What follows a comma
    /// in `query` begins the region or is the country code. A place or region is found by its German name as well.
    pub fn search(&self, query: &str) -> Vec<Place> {
        let (name, within) = query.split_once(',').unwrap_or((query, ""));
        let (name, within) = (folded(name), folded(within));
        if name.is_empty() {
            return Vec::new();
        }
        let names = self.names.get_or_init(|| self.sorted_names());
        let start = names.partition_point(|entry| folded(self.name(*entry)) < name);
        let mut found: HashMap<u32, (bool, Name)> = HashMap::new();
        for &entry in &names[start..] {
            let candidate = folded(self.name(entry));
            if !candidate.starts_with(&name) {
                break;
            }
            let exact = candidate == name;
            found.entry(entry.place).and_modify(|(known, _)| *known |= exact).or_insert((exact, entry));
        }
        found.retain(|&place, _| {
            let region = self.region(place);
            within.is_empty() || folded(region.country) == within || region.begins(&within)
        });
        let mut found: Vec<_> = found
            .into_values()
            .map(|(exact, entry)| {
                (exact, self.population(entry.place), self.place(entry.cell.into(), entry.place as usize))
            })
            .collect();
        found.sort_by_key(|(exact, population, place)| (Reverse(*exact), Reverse(*population), place.id));
        let mut found: Vec<Place> = found.into_iter().take(MAX_FOUND).map(|(_, _, place)| place).collect();
        if within.is_empty() && found.len() < MAX_FOUND {
            self.add_from_regions(&name, &mut found);
        }
        found
    }

    /// Fills `found` up with the most populous places of the regions that begin with `name`.
    fn add_from_regions(&self, name: &str, found: &mut Vec<Place>) {
        let regions: Vec<bool> = self.regions.iter().map(|region| region.begins(name)).collect();
        if !regions.contains(&true) {
            return;
        }
        let mut places = Vec::new();
        for (cell, bounds) in self.cells.windows(2).enumerate() {
            places.extend(
                (bounds[0]..bounds[1])
                    .filter(|&place| regions[self.region_index(place)])
                    .map(|place| (Reverse(self.population(place)), cell, place)),
            );
        }
        // Enough of them for those that are found by their own name already.
        places.sort_unstable();
        for (_, cell, place) in places.into_iter().take(2 * MAX_FOUND) {
            let place = self.place(cell, place as usize);
            if found.len() < MAX_FOUND && !found.contains(&place) {
                found.push(place);
            }
        }
    }

    fn sorted_names(&self) -> Vec<Name> {
        let mut names = Vec::with_capacity(self.places.len());
        for (cell, bounds) in (0_u16..).zip(self.cells.windows(2)) {
            for place in bounds[0]..bounds[1] {
                let bytes = &self.bytes[self.places[place as usize] as usize..];
                let others = bytes[12 + usize::from(bytes[11])] & !GERMAN;
                names.extend((0..=others).map(|number| Name { cell, place, number }));
            }
        }
        names.sort_by_cached_key(|entry| folded(self.name(*entry)));
        names
    }

    fn name(&self, entry: Name) -> &'static str {
        let mut at = self.places[entry.place as usize] as usize + 11;
        for number in 0..entry.number {
            // The number of the other names lies between the first name and them.
            at += 1 + usize::from(self.bytes[at]) + usize::from(number == 0);
        }
        // Checked to be UTF-8 when parsed.
        std::str::from_utf8(&self.bytes[at + 1..at + 1 + usize::from(self.bytes[at])]).unwrap_or_default()
    }

    fn population(&self, place: u32) -> u8 {
        self.bytes[self.places[place as usize] as usize + 10]
    }

    fn region_index(&self, place: u32) -> usize {
        let at = self.places[place as usize] as usize + 8;
        usize::from(u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]]))
    }

    fn region(&self, place: u32) -> &Region {
        &self.regions[self.region_index(place)]
    }

    /// The place at `index`, which lies in `cell`. Both come from the parsed index, so the bytes are there.
    fn place(&self, cell: usize, index: usize) -> Place {
        let bytes = &self.bytes[self.places[index] as usize..];
        let word = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let region = &self.regions[usize::from(word(8))];
        // Checked to be UTF-8 when parsed.
        let text = |at: usize| std::str::from_utf8(&bytes[at + 1..=at + usize::from(bytes[at])]).unwrap_or_default();
        let city = text(11);
        let others = 12 + city.len();
        let german_city = (bytes[others] & GERMAN != 0).then(|| text(others + 1));
        let filled = |name: &'static str| Some(name).filter(|name| !name.is_empty());
        let german_region = filled(region.german);
        let row = u32::try_from(cell / COLUMNS).unwrap_or(0);
        let column = u32::try_from(cell % COLUMNS).unwrap_or(0);
        Place {
            id: u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
            city,
            region: filled(region.name),
            german: (german_city.is_some() || german_region.is_some())
                .then(|| (german_city.unwrap_or(city), german_region.or(filled(region.name)))),
            country: region.country,
            latitude: f64::from(row) - 90.0 + f64::from(word(4)) / 65535.0,
            longitude: f64::from(column) - 180.0 + f64::from(word(6)) / 65535.0,
        }
    }
}

fn row(latitude: f64) -> usize {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to the rows first")]
    let row = (latitude.floor() + 90.0).clamp(0.0, 179.0) as usize;
    row
}

/// The column of a longitude, wrapped around the antimeridian.
fn column(longitude: f64) -> usize {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "wrapped into the columns first")]
    let column = (longitude.floor() + 180.0).rem_euclid(360.0) as usize;
    column.min(COLUMNS - 1)
}

/// The great-circle distance in metres, by the haversine formula.
pub fn distance(latitude: f64, longitude: f64, other_latitude: f64, other_longitude: f64) -> f64 {
    let (from, to) = (latitude.to_radians(), other_latitude.to_radians());
    let half_north = (to - from) / 2.0;
    let half_east = (other_longitude - longitude).to_radians() / 2.0;
    let a = half_north.sin().powi(2) + from.cos() * to.cos() * half_east.sin().powi(2);
    2.0 * EARTH_RADIUS * a.sqrt().min(1.0).asin()
}

struct Reader {
    bytes: &'static [u8],
    at: usize,
}

impl Reader {
    fn take(&mut self, count: usize) -> Result<&'static [u8], Invalid> {
        let bytes = self.bytes.get(self.at..self.at + count).ok_or(Invalid("the file ends early"))?;
        self.at += count;
        Ok(bytes)
    }

    fn u8(&mut self) -> Result<u8, Invalid> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Invalid> {
        let bytes = self.take(2)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self) -> Result<u32, Invalid> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn text(&mut self, length: u8) -> Result<&'static str, Invalid> {
        std::str::from_utf8(self.take(usize::from(length))?).map_err(|_| Invalid("a name is not UTF-8"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dataset in the file's format: regions as country and name, places as id, name, latitude, longitude and
    /// region. A name may hold others after bars, the first of them after an equals sign when it is the German one; the
    /// population falls with the id.
    fn dataset(regions: &[(&str, &str)], places: &[(u32, &str, f64, f64, u16)]) -> Vec<u8> {
        // As the script places them: a place on the antimeridian in the last column, not wrapped.
        let east = |longitude: f64| if longitude >= 180.0 { COLUMNS - 1 } else { column(longitude) };
        let cell = |latitude: f64, longitude: f64| row(latitude) * COLUMNS + east(longitude);
        let mut sorted = places.to_vec();
        sorted.sort_by_key(|&(id, _, latitude, longitude, _)| (cell(latitude, longitude), id));
        let mut bytes = MAGIC.to_vec();
        bytes.push(4);
        bytes.extend_from_slice(b"test");
        bytes.extend_from_slice(&u16::try_from(regions.len()).expect("few regions").to_le_bytes());
        for (country, name) in regions {
            bytes.extend_from_slice(country.as_bytes());
            let (name, german) = name.split_once('=').unwrap_or((name, ""));
            for name in [name, german] {
                bytes.push(u8::try_from(name.len()).expect("a short name"));
                bytes.extend_from_slice(name.as_bytes());
            }
        }
        let mut cells: Vec<(usize, u16)> = Vec::new();
        for &(_, _, latitude, longitude, _) in &sorted {
            match cells.last_mut() {
                Some((last, count)) if *last == cell(latitude, longitude) => *count += 1,
                _ => cells.push((cell(latitude, longitude), 1)),
            }
        }
        bytes.extend_from_slice(&u32::try_from(cells.len()).expect("few cells").to_le_bytes());
        for (cell, count) in cells {
            bytes.extend_from_slice(&u16::try_from(cell).expect("a cell").to_le_bytes());
            bytes.extend_from_slice(&count.to_le_bytes());
        }
        bytes.extend_from_slice(&u32::try_from(sorted.len()).expect("few places").to_le_bytes());
        for (id, name, latitude, longitude, region) in sorted {
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "within the cell")]
            let fraction = |value: f64, base: f64| ((value - base) * 65535.0).round() as u16;
            #[expect(clippy::cast_precision_loss, reason = "small numbers")]
            let (south, west) = (row(latitude) as f64 - 90.0, east(longitude) as f64 - 180.0);
            bytes.extend_from_slice(&id.to_le_bytes());
            bytes.extend_from_slice(&fraction(latitude, south).to_le_bytes());
            bytes.extend_from_slice(&fraction(longitude, west).to_le_bytes());
            bytes.extend_from_slice(&region.to_le_bytes());
            bytes.push(255 - u8::try_from(id).expect("a small id"));
            let german = if name.contains('=') { GERMAN } else { 0 };
            let mut names = name.split(['=', '|']).map(|name| (u8::try_from(name.len()).expect("a short name"), name));
            let (length, own) = names.next().expect("a name");
            bytes.push(length);
            bytes.extend_from_slice(own.as_bytes());
            bytes.push(u8::try_from(names.clone().count()).expect("few names") | german);
            for (length, other) in names {
                bytes.push(length);
                bytes.extend_from_slice(other.as_bytes());
            }
        }
        bytes
    }

    fn parse(bytes: Vec<u8>) -> Result<Gazetteer, Invalid> {
        Gazetteer::parse(Box::leak(bytes.into_boxed_slice()))
    }

    fn names(gazetteer: &Gazetteer, latitude: f64, longitude: f64) -> Option<(&'static str, Option<&'static str>)> {
        gazetteer.nearest(latitude, longitude).map(|place| (place.city, place.region))
    }

    /// Metres per degree of latitude.
    const DEGREE: f64 = EARTH_RADIUS * std::f64::consts::PI / 180.0;

    #[test]
    fn the_embedded_dataset_names_cities_with_region_and_country() {
        let places = embedded();
        assert!(places.version().starts_with("GeoNames 20"), "{}", places.version());
        let munich = places.nearest(48.1372, 11.5755).expect("a place in Munich");
        assert_eq!(
            (munich.id, munich.city, munich.region, munich.german, munich.country),
            (2_867_714, "Munich", Some("Bavaria"), Some(("München", Some("Bayern"))), "DE")
        );
        assert!((munich.latitude - 48.137_43).abs() < 1e-4 && (munich.longitude - 11.575_49).abs() < 1e-4);
        let esslingen = places.nearest(48.7407, 9.3108).expect("a place in Esslingen");
        assert_eq!((esslingen.city, esslingen.country), ("Esslingen", "DE"));
        assert_eq!(
            esslingen.german,
            Some(("Esslingen", Some("Baden-Württemberg"))),
            "the region alone has another name"
        );
        assert_eq!(places.nearest(51.5074, -0.1278).map(|place| (place.city, place.german)), Some(("London", None)));
        assert_eq!(places.nearest(42.6629, 21.1655).map(|place| place.country), Some("XK"));
        assert_eq!(places.nearest(-18.1416, 178.4419).map(|place| place.city), Some("Suva"));
        assert_eq!(places.nearest(40.0, -40.0), None, "the middle of the Atlantic");
    }

    #[test]
    fn the_nearest_place_within_reach_wins_and_ties_go_to_the_lower_id() {
        let regions = [("DE", "Baden-Württemberg"), ("DE", "")];
        let places = parse(dataset(
            &regions,
            &[
                (30, "Far", 48.0, 9.5, 0),
                (20, "Near", 48.0, 9.1, 0),
                (11, "Twin B", 50.0, 8.1, 1),
                (10, "Twin A", 50.0, 7.9, 1),
                // Across the border of a cell from the position asked about.
                (40, "Over the line", 47.999, 11.0, 0),
            ],
        ))
        .expect("valid");
        assert_eq!(names(&places, 48.0, 9.0), Some(("Near", Some("Baden-Württemberg"))));
        assert_eq!(names(&places, 50.0, 8.0), Some(("Twin A", None)));
        assert_eq!(names(&places, 48.001, 11.0), Some(("Over the line", Some("Baden-Württemberg"))));
    }

    #[test]
    fn positions_beyond_the_distance_or_outside_the_globe_have_no_place() {
        let places = parse(dataset(&[("NO", "")], &[(1, "Town", 60.0, 10.0, 0)])).expect("valid");
        let reach = MAX_DISTANCE / DEGREE;
        assert_eq!(names(&places, 60.0 + reach * 0.999, 10.0), Some(("Town", None)));
        assert_eq!(names(&places, 60.0 + reach * 1.001, 10.0), None);
        // At 60° a degree of longitude is half as long.
        assert_eq!(names(&places, 60.0, 10.0 + 2.0 * reach * 0.999), Some(("Town", None)));
        assert_eq!(names(&places, 60.0, 10.0 + 2.0 * reach * 1.001), None);
        for (latitude, longitude) in [(f64::NAN, 10.0), (60.0, f64::INFINITY), (90.5, 10.0), (60.0, -180.5)] {
            assert_eq!(names(&places, latitude, longitude), None, "{latitude}, {longitude}");
        }
    }

    #[test]
    fn places_are_found_across_the_antimeridian_and_near_the_poles() {
        let places = parse(dataset(
            &[("FJ", ""), ("AQ", "")],
            &[(1, "East", -16.8, 179.99, 0), (2, "Pole", -89.95, 30.0, 1), (3, "Edge", 10.0, 180.0, 0)],
        ))
        .expect("valid");
        assert_eq!(names(&places, -16.8, -179.99), Some(("East", None)));
        assert_eq!(names(&places, -89.99, -150.0), Some(("Pole", None)));
        assert_eq!(names(&places, -90.0, 0.0), Some(("Pole", None)));
        assert_eq!(names(&places, 10.0, -180.0), Some(("Edge", None)));
        assert_eq!(names(&places, 10.0, 179.9), Some(("Edge", None)));
    }

    fn found(gazetteer: &Gazetteer, query: &str) -> Vec<u32> {
        gazetteer.search(query).into_iter().map(|place| place.id).collect()
    }

    #[test]
    fn places_are_found_by_how_a_name_begins_without_case_and_accents() {
        let places = parse(dataset(
            &[("DE", "Bavaria"), ("FR", "Île-de-France"), ("PL", "")],
            &[
                (1, "Munich=München|Muenchen", 48.1, 11.6, 0),
                (2, "Münchberg", 50.2, 11.8, 0),
                (3, "Saint-Denis", 48.9, 2.4, 1),
                (4, "L’Haÿ-les-Roses", 48.8, 2.3, 1),
                (5, "Łódź", 51.8, 19.5, 2),
                (6, "Großostheim", 49.9, 9.1, 0),
            ],
        ))
        .expect("valid");

        assert_eq!(found(&places, "mün"), [1, 2]);
        assert_eq!(found(&places, "  MUNCHEN "), [1]);
        assert_eq!(found(&places, "Muench"), [1]);
        assert_eq!(places.search("münchen")[0].city, "Munich", "the place's own name");
        assert_eq!(found(&places, "munch"), [1, 2], "a place with several names is found once");
        assert_eq!(found(&places, "saint denis"), [3]);
        assert_eq!(found(&places, "l'hay les"), [4]);
        assert_eq!(found(&places, "lodz"), [5]);
        assert_eq!(found(&places, "Grossost"), [6]);
        assert_eq!(found(&places, "denis"), Vec::<u32>::new(), "only from the start");
        for nothing in ["", "  ", ", Bavaria", "-", "zzz"] {
            assert_eq!(found(&places, nothing), Vec::<u32>::new(), "{nothing:?}");
        }
    }

    #[test]
    fn the_exact_name_comes_first_then_the_most_populous_and_a_comma_narrows() {
        let regions = [("US", "Texas"), ("FR", "Île-de-France"), ("CA", "Ontario")];
        let mut all = vec![
            (9, "Paris", 33.7, -95.6, 0),
            (2, "Paris", 48.9, 2.4, 1),
            (8, "Paris", 43.2, -80.4, 2),
            (1, "Parish", 40.0, -80.0, 0),
        ];
        let places = parse(dataset(&regions, &all)).expect("valid");
        assert_eq!(found(&places, "Paris"), [2, 8, 9, 1]);
        assert_eq!(found(&places, "pari"), [1, 2, 8, 9]);
        assert_eq!(found(&places, "Paris, tex"), [9, 1]);
        assert_eq!(found(&places, "Paris,ile de"), [2]);
        assert_eq!(found(&places, "Paris, ca"), [8]);
        assert_eq!(found(&places, "Paris, Ohio"), Vec::<u32>::new());

        all.extend((10..40).map(|id| (id, "Parista", 10.0, 10.0, 0)));
        let places = parse(dataset(&regions, &all)).expect("valid");
        let found = found(&places, "par");
        assert_eq!((found.len(), &found[..5]), (MAX_FOUND, &[1, 2, 8, 9, 10][..]));
    }

    #[test]
    fn a_region_is_found_by_both_its_names_and_gives_its_most_populous_places() {
        let places = parse(dataset(
            &[("DE", "Bavaria=Bayern"), ("DE", "Hesse=Hessen"), ("AT", "")],
            &[
                (3, "Nuremberg=Nürnberg", 49.5, 11.1, 0),
                (1, "Munich=München", 48.1, 11.6, 0),
                (9, "Bavaria Village", 47.0, 10.0, 0),
                (2, "Kassel", 51.3, 9.5, 1),
                (4, "Hesselbach", 49.6, 9.1, 0),
                (5, "Wels", 48.2, 14.0, 2),
            ],
        ))
        .expect("valid");
        assert_eq!(found(&places, "bayern"), [1, 3, 4, 9]);
        assert_eq!(found(&places, "Bavaria"), [9, 1, 3, 4], "the place of that name first, and only once");
        assert_eq!(found(&places, "hesse"), [4, 2]);
        assert_eq!(found(&places, "Nürnberg, Bayern"), [3]);
        assert_eq!(found(&places, "nuremberg, bav"), [3]);
        assert_eq!(found(&places, "Bayern, DE"), Vec::<u32>::new(), "before a comma stands a place");
        assert_eq!(places.search("nürn")[0].german, Some(("Nürnberg", Some("Bayern"))));
        assert_eq!(places.search("Kassel")[0].german, Some(("Kassel", Some("Hessen"))));
        assert_eq!(places.search("Wels")[0].german, None);
    }

    #[test]
    fn the_embedded_dataset_finds_places_by_their_german_and_english_names() {
        let first = |query: &str| embedded().search(query).first().map(|place| (place.city, place.country));
        assert_eq!(first("München"), Some(("Munich", "DE")));
        assert_eq!(first("Wien"), Some(("Vienna", "AT")));
        assert_eq!(first("Cologne"), Some(("Köln", "DE")));
        assert_eq!(first("Mailand"), Some(("Milan", "IT")));
        assert_eq!(first("Breslau"), Some(("Wrocław", "PL")), "what it was called before finds it as well");
        assert_eq!(first("Bayern"), Some(("Munich", "DE")));
        assert_eq!(first("Paris"), Some(("Paris", "FR")));
        assert_eq!(first("Paris, Texas"), Some(("Paris", "US")));
        let munich = embedded().search("Munich")[0];
        assert_eq!(embedded().nearest(munich.latitude, munich.longitude), Some(munich), "choosing it leads back to it");
    }

    #[test]
    fn damaged_files_are_refused() {
        let valid = dataset(&[("DE", "")], &[(1, "Town", 48.0, 9.0, 0), (2, "Other", 10.0, 9.0, 0)]);
        assert!(parse(valid.clone()).is_ok());
        let error = |bytes: Vec<u8>| parse(bytes).expect_err("refused").0;

        let mut magic = valid.clone();
        magic[0] = b'X';
        assert_eq!(error(magic), "not a places dataset");
        assert_eq!(error(valid[..valid.len() - 1].to_vec()), "the file ends early");
        let mut longer = valid.clone();
        longer.push(0);
        assert_eq!(error(longer), "bytes follow the last place");
        // The regions start after the magic, the version and their count.
        let region = MAGIC.len() + 1 + 4 + 2;
        let mut lowercase = valid.clone();
        lowercase[region] = b'd';
        assert_eq!(error(lowercase), "a country code is not two capital letters");
        let cells = region + 4;
        let mut unordered = valid.clone();
        unordered.swap(cells + 4, cells + 8);
        unordered.swap(cells + 5, cells + 9);
        assert_eq!(error(unordered), "the cells are out of order");
        let mut miscounted = valid.clone();
        miscounted[cells + 6] = 2;
        assert_eq!(error(miscounted), "the cells do not count the places");
        let mut unnamed = valid.clone();
        *unnamed.last_mut().expect("the number of other names") = GERMAN;
        assert_eq!(error(unnamed), "a German name is missing");
        let first = cells + 4 + 8 + 4;
        let mut unknown = valid.clone();
        unknown[first + 8] = 1;
        assert_eq!(error(unknown), "a place names an unknown region");
        let mut garbled = valid;
        garbled[first + 12] = 0xFF;
        assert_eq!(error(garbled), "a name is not UTF-8");
    }
}
