//! The embeddings of every asset in memory, quantised to int8, for a brute-force scan of the libraries a user may
//! see. The scan only preselects; the best candidates are scored again from the f16 values in the database.

use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

use elea_media::MediaKind;
use rusqlite::Connection;
use uuid::Uuid;

use crate::db;
use crate::db::embeddings::{Change, Facets};

/// The embeddings of one model, kept up to date by [`Index::refresh`].
#[derive(Debug)]
pub struct Index {
    model: &'static str,
    dimensions: usize,
    inner: RwLock<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    /// The sequence number up to which changes were taken in.
    seq: i64,
    slots: HashMap<Uuid, usize>,
    entries: Vec<Entry>,
    /// The vectors of `entries`, one after another.
    values: Vec<i8>,
    /// Libraries by their number in [`Entry::library`].
    libraries: Vec<Uuid>,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    asset: Uuid,
    library: u32,
    kind: MediaKind,
    favourite: bool,
    archived: bool,
    listed: bool,
    place: Option<u32>,
    placed: i64,
    /// What one step of the int8 values is worth.
    scale: f32,
}

/// Which assets a scan looks at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub libraries: Vec<Uuid>,
    pub kind: Option<MediaKind>,
    pub favourites: bool,
    pub archived: bool,
    pub place: Option<u32>,
    /// From and before, as the timeline places assets.
    pub placed: (Option<i64>, Option<i64>),
}

impl Index {
    pub fn new(model: &'static str, dimensions: usize) -> Self {
        Self { model, dimensions, inner: RwLock::new(Inner::default()) }
    }

    /// Takes in what changed in the database since the last refresh; the first one reads every embedding. Searches
    /// wait meanwhile.
    pub fn refresh(&self, conn: &Connection) -> rusqlite::Result<()> {
        let mut inner = self.inner.write().unwrap_or_else(PoisonError::into_inner);
        // Read first: whatever commits later has a higher number and is taken in by the next refresh.
        let seq = db::current_seq(conn)?;
        db::embeddings::changes_since(conn, self.model, inner.seq, |change| match change {
            Change::Gone(asset) => inner.remove(asset, self.dimensions),
            Change::Embedded { asset, facets, vector } if vector.len() == self.dimensions => {
                inner.set(asset, facets, &vector);
            }
            Change::Embedded { asset, vector, .. } => {
                tracing::warn!(%asset, length = vector.len(), "an embedding of the wrong length is left out");
                inner.remove(asset, self.dimensions);
            }
        })?;
        inner.seq = seq;
        Ok(())
    }

    /// Up to `limit` assets in `scope` whose embedding is closest to `query`, the closest first, with their
    /// approximate cosine similarity.
    pub fn scan(&self, query: &[f32], scope: &Scope, limit: usize) -> Vec<(Uuid, f32)> {
        let inner = self.inner.read().unwrap_or_else(PoisonError::into_inner);
        if query.len() != self.dimensions || limit == 0 {
            return Vec::new();
        }
        let libraries: Vec<u32> = scope
            .libraries
            .iter()
            .filter_map(|library| inner.libraries.iter().position(|known| known == library))
            .filter_map(|position| u32::try_from(position).ok())
            .collect();
        let (query, query_scale) = quantise(query);
        let mut best: Vec<(f32, usize)> = Vec::with_capacity(limit + 1);
        for (slot, entry) in inner.entries.iter().enumerate() {
            if !libraries.contains(&entry.library) || !scope.admits(entry) {
                continue;
            }
            let values = &inner.values[slot * self.dimensions..(slot + 1) * self.dimensions];
            let similarity = dot(&query, values) * entry.scale;
            if best.len() == limit && best.last().is_some_and(|&(worst, _)| similarity <= worst) {
                continue;
            }
            let at = best.partition_point(|&(other, _)| other >= similarity);
            best.insert(at, (similarity, slot));
            best.truncate(limit);
        }
        best.into_iter().map(|(score, slot)| (inner.entries[slot].asset, score * query_scale)).collect()
    }

    pub fn len(&self) -> usize {
        self.inner.read().unwrap_or_else(PoisonError::into_inner).entries.len()
    }
}

impl Inner {
    fn set(&mut self, asset: Uuid, facets: Facets, vector: &[f32]) {
        let library = self.libraries.iter().position(|known| *known == facets.library).unwrap_or_else(|| {
            self.libraries.push(facets.library);
            self.libraries.len() - 1
        });
        let (values, scale) = quantise(vector);
        let entry = Entry {
            asset,
            // A household has a handful of libraries.
            library: u32::try_from(library).unwrap_or(u32::MAX),
            kind: facets.kind,
            favourite: facets.favourite,
            archived: facets.archived,
            listed: facets.listed,
            place: facets.place,
            placed: facets.placed,
            scale,
        };
        if let Some(&slot) = self.slots.get(&asset) {
            self.entries[slot] = entry;
            self.values[slot * values.len()..(slot + 1) * values.len()].copy_from_slice(&values);
        } else {
            self.slots.insert(asset, self.entries.len());
            self.entries.push(entry);
            self.values.extend_from_slice(&values);
        }
    }

    fn remove(&mut self, asset: Uuid, dimensions: usize) {
        let Some(slot) = self.slots.remove(&asset) else {
            return;
        };
        let last = self.entries.len() - 1;
        self.entries.swap_remove(slot);
        if slot != last {
            self.values.copy_within(last * dimensions..(last + 1) * dimensions, slot * dimensions);
            self.slots.insert(self.entries[slot].asset, slot);
        }
        self.values.truncate(last * dimensions);
    }
}

impl Scope {
    fn admits(&self, entry: &Entry) -> bool {
        entry.listed
            && entry.archived == self.archived
            && (!self.favourites || entry.favourite)
            && self.kind.is_none_or(|kind| kind == entry.kind)
            && self.place.is_none_or(|place| entry.place == Some(place))
            && self.placed.0.is_none_or(|from| entry.placed >= from)
            && self.placed.1.is_none_or(|before| entry.placed < before)
    }
}

/// The int8 values of `vector` and what one step is worth: the largest magnitude maps to 127.
fn quantise(vector: &[f32]) -> (Vec<i8>, f32) {
    let largest = vector.iter().fold(0.0_f32, |largest, value| largest.max(value.abs()));
    if largest == 0.0 || !largest.is_finite() {
        return (vec![0; vector.len()], 0.0);
    }
    let scale = largest / 127.0;
    #[expect(clippy::cast_possible_truncation, reason = "the value is rounded and lies within -127 to 127")]
    let values = vector.iter().map(|value| (value / scale).round().clamp(-127.0, 127.0) as i8).collect();
    (values, scale)
}

fn dot(a: &[i8], b: &[i8]) -> f32 {
    let sum: i32 = a.iter().zip(b).map(|(&a, &b)| i32::from(a) * i32::from(b)).sum();
    #[expect(clippy::cast_precision_loss, reason = "the sum of 768 products of int8 fits the f32 mantissa")]
    let sum = sum as f32;
    sum
}

#[cfg(test)]
mod tests {
    use elea_media::MediaKind;
    use uuid::Uuid;

    use super::{Index, Scope, quantise};
    use crate::db::embeddings::Facets;

    const LIBRARY: Uuid = Uuid::from_u128(1);

    type Narrow = fn(&mut Scope);

    fn facets() -> Facets {
        Facets {
            library: LIBRARY,
            kind: MediaKind::Image,
            favourite: false,
            archived: false,
            listed: true,
            place: None,
            placed: 1_000,
        }
    }

    fn scope() -> Scope {
        Scope {
            libraries: vec![LIBRARY],
            kind: None,
            favourites: false,
            archived: false,
            place: None,
            placed: (None, None),
        }
    }

    fn unit(dimension: usize) -> Vec<f32> {
        let mut vector = vec![0.0; 4];
        vector[dimension] = 1.0;
        vector
    }

    fn index(entries: &[(Uuid, Facets, Vec<f32>)]) -> Index {
        let index = Index::new("test", 4);
        let mut inner = index.inner.write().expect("lock");
        for (asset, facets, vector) in entries {
            inner.set(*asset, *facets, vector);
        }
        drop(inner);
        index
    }

    #[test]
    fn quantising_keeps_the_direction() {
        let (values, scale) = quantise(&[0.5, -0.25, 0.0, 0.125]);
        assert_eq!(values, vec![127, -64, 0, 32]);
        assert!((scale - 0.5 / 127.0).abs() < 1e-9);
        assert_eq!(quantise(&[0.0; 3]), (vec![0; 3], 0.0));
        assert_eq!(quantise(&[f32::INFINITY, 1.0]).1, 0.0);
    }

    #[test]
    fn finds_the_closest_first_with_their_similarity() {
        let (a, b, c) = (Uuid::from_u128(10), Uuid::from_u128(11), Uuid::from_u128(12));
        let index = index(&[(a, facets(), unit(0)), (b, facets(), vec![0.6, 0.8, 0.0, 0.0]), (c, facets(), unit(2))]);

        let found = index.scan(&unit(0), &scope(), 2);

        assert_eq!(found.iter().map(|(asset, _)| *asset).collect::<Vec<_>>(), vec![a, b]);
        assert!((found[0].1 - 1.0).abs() < 0.02 && (found[1].1 - 0.6).abs() < 0.02, "{found:?}");
        assert_eq!(index.scan(&unit(0), &scope(), 0), []);
        assert_eq!(index.scan(&[1.0], &scope(), 5), [], "a query of another length finds nothing");
    }

    #[test]
    fn keeps_to_the_scope() {
        let other = Uuid::from_u128(2);
        let cases: [(Facets, Narrow); 7] = [
            (Facets { library: other, ..facets() }, |_| {}),
            (Facets { listed: false, ..facets() }, |_| {}),
            (Facets { archived: true, ..facets() }, |_| {}),
            (facets(), |scope| scope.favourites = true),
            (facets(), |scope| scope.kind = Some(MediaKind::Video)),
            (Facets { place: Some(7), ..facets() }, |scope| scope.place = Some(8)),
            (facets(), |scope| scope.placed = (Some(1_001), None)),
        ];
        for (number, (facets, narrow)) in cases.into_iter().enumerate() {
            let index = index(&[(Uuid::from_u128(10), facets, unit(0))]);
            let mut scope = scope();
            narrow(&mut scope);
            assert_eq!(index.scan(&unit(0), &scope, 5), [], "case {number}");
        }
        let index = index(&[(Uuid::from_u128(10), Facets { archived: true, favourite: true, ..facets() }, unit(0))]);
        let scope = Scope { archived: true, favourites: true, placed: (Some(1_000), Some(1_001)), ..scope() };
        assert_eq!(index.scan(&unit(0), &scope, 5).len(), 1);
    }

    #[test]
    fn replacing_and_removing_keep_the_vectors_in_their_slots() {
        let (a, b, c) = (Uuid::from_u128(10), Uuid::from_u128(11), Uuid::from_u128(12));
        let index = index(&[(a, facets(), unit(0)), (b, facets(), unit(1)), (c, facets(), unit(2))]);
        {
            let mut inner = index.inner.write().expect("lock");
            inner.remove(a, 4);
            inner.remove(Uuid::from_u128(99), 4);
            inner.set(b, facets(), &unit(3));
        }

        assert_eq!(index.len(), 2);
        assert_eq!(index.scan(&unit(2), &scope(), 1)[0].0, c, "the last entry moved into the freed slot");
        assert_eq!(index.scan(&unit(3), &scope(), 1)[0].0, b);
        assert!(index.scan(&unit(0), &scope(), 5).iter().all(|(_, score)| *score < 0.01));
        assert_eq!(index.inner.read().expect("lock").values.len(), 8);
    }

    #[test]
    #[ignore = "a measurement: mise run test:ml"]
    fn scans_two_hundred_thousand_photos() {
        const COUNT: u128 = 200_000;
        let index = Index::new("bench", 768);
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            #[expect(clippy::cast_precision_loss, reason = "random values")]
            let value = (state >> 40) as f32 / (1 << 24) as f32 - 0.5;
            value
        };
        {
            let mut inner = index.inner.write().expect("lock");
            for id in 0..COUNT {
                let vector: Vec<f32> = (0..768).map(|_| random()).collect();
                inner.set(Uuid::from_u128(id), facets(), &vector);
            }
        }
        let query: Vec<f32> = (0..768).map(|_| random()).collect();
        let mut fastest = std::time::Duration::MAX;
        for _ in 0..10 {
            let started = std::time::Instant::now();
            assert_eq!(index.scan(&query, &scope(), 1000).len(), 1000);
            fastest = fastest.min(started.elapsed());
        }
        println!("scanned {COUNT} vectors in {fastest:.2?}");
    }
}
