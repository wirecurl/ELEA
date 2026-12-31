//! Grouping faces into people, one face at a time.
//!
//! Every new face is compared with the faces of the library: it joins the person it is close to, founds a person with
//! faces nobody has yet when they are from enough different moments, is suggested for a person when it is less close,
//! or waits. A face that got a person makes the server look again at the waiting ones close to it, so people grow
//! from what is sure to what is less so. Two people never become one.
//!
//! A face it gave a person may be doubted, as after a user took a similar one from them. It stays while it is still
//! close to the person, not closer to those users refused, and not as close to somebody else with a name. What a user
//! said about a face is never touched.
//!
//! This is density-based clustering made incremental: a person is a dense region of faces, faces between two people
//! join neither, and the many strangers of a photo library stay outside, which is what they are.

use std::collections::{HashMap, HashSet, VecDeque};

use uuid::Uuid;

use crate::vectors::{dot, inverse_length};

// How the thresholds were found is in docs/concept.md; `mise run test:ml` measures them.

/// A clear face joins a person whose closest faces are at least this similar to it.
const JOIN: f32 = 0.5;
/// The same for a face that is not clear.
const JOIN_UNCLEAR: f32 = 0.6;
/// By how much the person must be closer than the next one.
const MARGIN: f32 = 0.1;
/// By how much a face must be closer to those users refused than to the person to be rather one of them.
const REFUSED: f32 = 0.03;
/// From here a face is suggested for a person; a user decides.
const SUGGEST: f32 = 0.32;
/// Two people whose mean faces are at least this similar may be one; a user decides.
const SAME: f32 = 0.55;
/// How many of a person's faces a new one is compared by.
const CLOSEST: usize = 3;
/// A person needs faces from this many moments, so a passer-by in a row of photos does not become one.
const MOMENTS: usize = 3;
/// A face is clear, so it may speak for a person, from this many pixels on its shorter side and this clarity. Blurred
/// faces are alike whoever they show: with less, the crowd behind a stage becomes a dozen people who do not exist.
pub const CLEAR_PIXELS: u32 = 50;
pub const CLEAR_CLARITY: u32 = 18;

/// A face as the grouping sees it.
#[derive(Debug, Clone)]
pub struct Face {
    pub id: Uuid,
    pub asset: Uuid,
    pub moment: Moment,
    pub person: Option<Uuid>,
    pub basis: Basis,
    /// Large and sharp enough to tell people apart by. Other faces may join a person but never speak for one.
    pub clear: bool,
    /// To be looked at now.
    pub pending: bool,
    pub vector: Vec<i8>,
}

/// What the person of a face rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Basis {
    /// A user said so.
    Confirmed,
    /// The grouping found it, if the face has a person at all.
    Found,
    /// The grouping found it and looks at it again: the face may lose the person.
    Doubted,
}

/// Faces of one moment, such as a burst or several shots in a minute, show the same scene and count once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Moment {
    /// By the clock of the camera.
    Minute(i64),
    /// Of a photo without a capture time.
    Asset(Uuid),
}

/// What users decided, and what the photos rule out.
#[derive(Debug, Default)]
pub struct Rules {
    /// Faces that are not the person.
    pub rejected: HashSet<(Uuid, Uuid)>,
    /// People who are not the same, each pair in the order of their ids.
    pub apart: HashSet<(Uuid, Uuid)>,
    /// The people with a name: two of them are not the same.
    pub named: HashSet<Uuid>,
    /// The faces with their people in the photos of the faces to place: nobody is in a photo twice.
    pub present: HashMap<Uuid, Vec<(Uuid, Uuid)>>,
}

/// What the grouping found. The caller stores it.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// New people.
    pub people: Vec<Uuid>,
    /// The faces that got a person.
    pub joined: Vec<(Uuid, Uuid)>,
    /// The faces that got none, with the person they may be.
    pub suggested: Vec<(Uuid, Option<Uuid>)>,
    /// The faces that had a person, whose surroundings were looked at.
    pub seen: Vec<Uuid>,
    /// The doubted faces that stay who they are.
    pub kept: Vec<Uuid>,
    /// The doubted faces that are no longer the person they were. What they are now is in `joined` or `suggested`.
    pub lost: Vec<(Uuid, Uuid)>,
    /// The pairs of people who may be one, the most alike first, each in the order of their ids.
    pub alike: Vec<(Uuid, Uuid, f32)>,
}

/// Whether two faces are so alike that they are one person's.
pub fn alike(one: &[i8], other: &[i8]) -> bool {
    one.len() == other.len() && dot(one, other) * inverse_length(one) * inverse_length(other) >= JOIN
}

/// Finds people for the pending faces of a library, in their order.
pub fn group(faces: Vec<Face>, rules: Rules) -> Found {
    let mut library = Library::new(faces, rules);
    let mut found = Found::default();
    let mut suggested = HashMap::new();
    let doubted = library.recheck(&mut suggested);
    let mut waiting: VecDeque<usize> = (0..library.faces.len()).filter(|&face| library.faces[face].pending).collect();
    while let Some(face) = waiting.pop_front() {
        library.faces[face].pending = false;
        let near = library.similarities(face);
        let grown = if library.faces[face].person.is_some() {
            found.seen.push(library.faces[face].id);
            vec![face]
        } else {
            match library.place(face, &near) {
                Place::Joins(person) => {
                    library.give(face, person, &mut found);
                    vec![face]
                }
                Place::Founds(faces) => {
                    let person = Uuid::now_v7();
                    found.people.push(person);
                    for &face in &faces {
                        library.give(face, person, &mut found);
                    }
                    faces
                }
                Place::Waits(suggestion) => {
                    suggested.insert(library.faces[face].id, suggestion);
                    continue;
                }
            }
        };
        for member in grown {
            suggested.remove(&library.faces[member].id);
            if !library.faces[member].clear {
                continue;
            }
            // The waiting faces close to one that got a person may now be that person too.
            let near = if member == face { near.clone() } else { library.similarities(member) };
            for (other, similarity) in near.into_iter().enumerate() {
                let other_face = &mut library.faces[other];
                if similarity >= SUGGEST && other_face.person.is_none() && !other_face.pending {
                    other_face.pending = true;
                    waiting.push_back(other);
                }
            }
        }
    }
    found.suggested = suggested.into_iter().collect();
    for (face, person) in doubted {
        let Face { id, person: now, .. } = library.faces[face];
        if now == Some(person) {
            found.joined.retain(|(joined, _)| *joined != id);
            found.kept.push(id);
        } else {
            found.lost.push((id, person));
        }
    }
    found.alike = library.alike_people();
    found
}

/// What becomes of a face that is looked at.
enum Place {
    Joins(Uuid),
    /// It is a new person together with these faces, itself among them.
    Founds(Vec<usize>),
    /// Nobody yet, but perhaps this person.
    Waits(Option<Uuid>),
}

/// The faces of one library with their vectors side by side.
struct Library {
    faces: Vec<Face>,
    dimensions: usize,
    vectors: Vec<i8>,
    /// One over the length of each vector.
    scales: Vec<f32>,
    rules: Rules,
    /// Whom users said each face is not, by the index of the face.
    refused: HashMap<usize, Vec<Uuid>>,
}

/// How alike a face is to a person.
#[derive(Debug, Clone, Copy)]
struct Candidate {
    person: Uuid,
    similarity: f32,
    /// The same by the faces users confirmed, if there are any.
    confirmed: Option<f32>,
    /// How alike it is to the faces users said are not the person.
    refused: f32,
}

impl Candidate {
    /// Whether the face is rather one of those users refused. Where nobody confirmed any, all of the person's have to
    /// do, among which there may be more wrong ones.
    fn is_contested(&self) -> bool {
        self.refused >= SUGGEST && self.refused - self.confirmed.unwrap_or(self.similarity) > REFUSED
    }
}

impl Library {
    /// Faces whose vector has another length than the first one's are left out.
    fn new(mut faces: Vec<Face>, rules: Rules) -> Self {
        let dimensions = faces.first().map_or(0, |face| face.vector.len());
        faces.retain(|face| face.vector.len() == dimensions);
        let mut vectors = Vec::with_capacity(faces.len() * dimensions);
        for face in &mut faces {
            vectors.append(&mut std::mem::take(&mut face.vector));
        }
        let scales =
            (0..faces.len()).map(|face| inverse_length(&vectors[face * dimensions..(face + 1) * dimensions])).collect();
        let mut by_face: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        for &(face, person) in &rules.rejected {
            by_face.entry(face).or_default().push(person);
        }
        let refused =
            faces.iter().enumerate().filter_map(|(index, face)| Some((index, by_face.remove(&face.id)?))).collect();
        Self { faces, dimensions, vectors, scales, rules, refused }
    }

    fn vector(&self, face: usize) -> &[i8] {
        &self.vectors[face * self.dimensions..(face + 1) * self.dimensions]
    }

    fn similarity(&self, face: usize, other: usize) -> f32 {
        dot(self.vector(face), self.vector(other)) * self.scales[face] * self.scales[other]
    }

    /// How alike the face is to each of the library.
    fn similarities(&self, face: usize) -> Vec<f32> {
        (0..self.faces.len()).map(|other| self.similarity(face, other)).collect()
    }

    fn give(&mut self, face: usize, person: Uuid, found: &mut Found) {
        let face = &mut self.faces[face];
        face.person = Some(person);
        face.pending = false;
        self.rules.present.entry(face.asset).or_default().push((face.id, person));
        found.joined.push((face.id, person));
    }

    /// Takes the person from the doubted faces that are not surely theirs: one that is hardly them waits to be placed,
    /// one between them and somebody else is `suggested` for them. Returns all doubted ones with the person they had.
    fn recheck(&mut self, suggested: &mut HashMap<Uuid, Option<Uuid>>) -> Vec<(usize, Uuid)> {
        let doubted: Vec<(usize, Uuid)> = (0..self.faces.len())
            .filter(|&face| self.faces[face].basis == Basis::Doubted)
            .filter_map(|face| Some((face, self.faces[face].person?)))
            .collect();
        // Wrong faces hold each other up, so those left are looked at again until nobody goes any more.
        let mut left = doubted.clone();
        while !left.is_empty() {
            let (stay, go): (Vec<_>, Vec<_>) = left.into_iter().partition(|&(face, person)| self.holds(face, person));
            for &(face, _) in &go {
                self.take(face);
                self.faces[face].pending = true;
            }
            let shrunk: HashSet<Uuid> = go.into_iter().map(|(_, person)| person).collect();
            left = stay.into_iter().filter(|(_, person)| shrunk.contains(person)).collect();
        }
        // Only once, by all that are left: two people much alike would else take each other apart.
        let unsure: Vec<(usize, Uuid)> = doubted
            .iter()
            .copied()
            .filter(|&(face, person)| self.faces[face].person.is_some() && self.is_between(face, person))
            .collect();
        for (face, person) in unsure {
            self.take(face);
            suggested.insert(self.faces[face].id, Some(person));
        }
        doubted
    }

    fn take(&mut self, face: usize) {
        let face = &mut self.faces[face];
        face.person = None;
        if let Some(present) = self.rules.present.get_mut(&face.asset) {
            present.retain(|(other, _)| *other != face.id);
        }
    }

    /// Whether a face is still like `person`, and nobody else is clearly closer. One there is nothing to compare with
    /// stays.
    fn holds(&self, face: usize, person: Uuid) -> bool {
        let candidates = self.candidates(face, |other| self.similarity(face, other));
        let Some(own) = candidates.iter().find(|candidate| candidate.person == person) else { return true };
        own.similarity >= self.least(face)
            && !own.is_contested()
            && !candidates.iter().any(|other| !other.is_contested() && other.similarity - own.similarity >= MARGIN)
    }

    /// Whether a face of `person` is about as close to somebody else whom the photo does not show beside. Both have a
    /// name: others may be one person, and then either is as good.
    fn is_between(&self, face: usize, person: Uuid) -> bool {
        let candidates = self.candidates(face, |other| self.similarity(face, other));
        let own = candidates.iter().find(|candidate| candidate.person == person);
        let named = |person| self.rules.named.contains(&person);
        own.is_some_and(|own| {
            named(person)
                && candidates.iter().any(|other| {
                    other.person != person
                        && named(other.person)
                        && !other.is_contested()
                        && own.similarity - other.similarity < MARGIN
                        && !self.is_present(face, other.person)
                })
        })
    }

    /// How alike a face has to be to a person to be theirs.
    fn least(&self, face: usize) -> f32 {
        if self.faces[face].clear { JOIN } else { JOIN_UNCLEAR }
    }

    /// Whether another face in the photo of `face` is `person`.
    fn is_present(&self, face: usize, person: Uuid) -> bool {
        let Face { id, asset, .. } = self.faces[face];
        let present = self.rules.present.get(&asset);
        present.is_some_and(|present| present.iter().any(|&(other, shown)| other != id && shown == person))
    }

    /// The people the face may be by the clear faces of each, the most alike first. `alike` tells how much another face
    /// is like it.
    fn candidates(&self, face: usize, alike: impl Fn(usize) -> f32) -> Vec<Candidate> {
        #[derive(Default)]
        struct Faces {
            all: Closest,
            confirmed: Closest,
            refused: Closest,
        }
        let mut people: HashMap<Uuid, Faces> = HashMap::new();
        for (index, other) in self.faces.iter().enumerate().filter(|(index, other)| *index != face && other.clear) {
            let refused = self.refused.get(&index).map_or(&[][..], Vec::as_slice);
            if other.person.is_none() && refused.is_empty() {
                continue;
            }
            let similarity = alike(index);
            if let Some(person) = other.person {
                let faces = people.entry(person).or_default();
                faces.all.add(similarity, other.moment);
                if other.basis == Basis::Confirmed {
                    faces.confirmed.add(similarity, other.moment);
                }
            }
            for &person in refused.iter().filter(|person| other.person != Some(**person)) {
                people.entry(person).or_default().refused.add(similarity, other.moment);
            }
        }
        let id = self.faces[face].id;
        let mut candidates: Vec<Candidate> = people
            .into_iter()
            .filter(|&(person, _)| !self.rules.rejected.contains(&(id, person)))
            .filter_map(|(person, faces)| {
                Some(Candidate {
                    person,
                    similarity: faces.all.mean()?,
                    confirmed: faces.confirmed.mean(),
                    refused: faces.refused.mean().unwrap_or(0.0),
                })
            })
            .collect();
        candidates.sort_by(|a, b| b.similarity.total_cmp(&a.similarity).then(a.person.cmp(&b.person)));
        candidates
    }

    fn place(&self, face: usize, alike: &[f32]) -> Place {
        let candidates = self.candidates(face, |other| alike[other]);
        let (contested, people): (Vec<Candidate>, Vec<Candidate>) =
            candidates.into_iter().partition(Candidate::is_contested);
        // Someone the photo shows already is not this face, but still a rival: it may be their twin or their mirror
        // image, and then it is hardly the next one like them.
        let absent = |candidate: &&Candidate| !self.is_present(face, candidate.person);
        let first = people.iter().find(absent);
        let asked = self.asked(face, &contested);
        if let Some(first) = first
            && first.similarity >= self.least(face)
        {
            let second = people.iter().find(|other| other.person != first.person).map_or(0.0, |other| other.similarity);
            if let Some(asked) = asked
                && first.similarity - asked.similarity < MARGIN
            {
                let named = self.rules.named.contains(&first.person);
                return Place::Waits(Some(if named { first.person } else { asked.person }));
            }
            // Between two people it is a user's call, and certainly nobody new.
            return if first.similarity - second >= MARGIN {
                Place::Joins(first.person)
            } else {
                Place::Waits(Some(first.person))
            };
        }
        if let Some(asked) = asked {
            return Place::Waits(Some(asked.person));
        }
        if self.faces[face].clear
            && let Some(faces) = self.founders(face, alike)
        {
            return Place::Founds(faces);
        }
        let close = |candidate: &&Candidate| candidate.similarity >= SUGGEST;
        let suggestion = first.filter(close).or_else(|| contested.iter().find(absent).filter(close));
        Place::Waits(suggestion.map(|candidate| candidate.person))
    }

    /// Whom with a name a face would join, were it not closer to those users refused. It is a user's call then: until
    /// they answer it founds nobody new, and joins only somebody clearly closer.
    fn asked(&self, face: usize, candidates: &[Candidate]) -> Option<Candidate> {
        candidates.iter().copied().find(|candidate| {
            candidate.is_contested()
                && candidate.similarity >= self.least(face)
                && self.rules.named.contains(&candidate.person)
                && !self.is_present(face, candidate.person)
        })
    }

    /// The faces that are one person with `face`, when nobody has them yet and they are from enough moments.
    fn founders(&self, face: usize, alike: &[f32]) -> Option<Vec<usize>> {
        let mut close: Vec<usize> = (0..self.faces.len())
            .filter(|&other| other != face && alike[other] >= JOIN)
            .filter(|&other| self.faces[other].clear && self.faces[other].person.is_none())
            .collect();
        close.sort_by(|&a, &b| alike[b].total_cmp(&alike[a]));
        let mut group = vec![face];
        for other in close {
            let elsewhere = group.iter().all(|&member| self.faces[member].asset != self.faces[other].asset);
            let similarity = group.iter().map(|&member| self.similarity(member, other)).sum::<f32>();
            if elsewhere
                && similarity >= JOIN * number(group.len())
                && self.asked(other, &self.candidates(other, |known| self.similarity(other, known))).is_none()
            {
                group.push(other);
            }
        }
        let moments: HashSet<Moment> = group.iter().map(|&member| self.faces[member].moment).collect();
        (moments.len() >= MOMENTS).then_some(group)
    }

    /// The pairs of people whose mean faces are so alike that they may be one, unless users said otherwise.
    fn alike_people(&self) -> Vec<(Uuid, Uuid, f32)> {
        let mut sums: HashMap<Uuid, Vec<f32>> = HashMap::new();
        for (index, face) in self.faces.iter().enumerate().filter(|(_, face)| face.clear) {
            let Some(person) = face.person else { continue };
            let sum = sums.entry(person).or_insert_with(|| vec![0.0; self.dimensions]);
            for (sum, &value) in sum.iter_mut().zip(self.vector(index)) {
                *sum += f32::from(value) * self.scales[index];
            }
        }
        let mut people: Vec<(Uuid, Vec<f32>)> = sums.into_iter().collect();
        people.sort_by_key(|(person, _)| *person);
        for (_, sum) in &mut people {
            let length = sum.iter().map(|value| value * value).sum::<f32>().sqrt();
            for value in sum.iter_mut() {
                *value /= length;
            }
        }
        let mut pairs = Vec::new();
        for (index, (person, mean)) in people.iter().enumerate() {
            for (other, other_mean) in &people[index + 1..] {
                let similarity: f32 = mean.iter().zip(other_mean).map(|(a, b)| a * b).sum();
                if similarity >= SAME && !self.rules.apart.contains(&(*person, *other)) {
                    pairs.push((*person, *other, similarity));
                }
            }
        }
        pairs.sort_by(|a, b| b.2.total_cmp(&a.2));
        pairs
    }
}

/// A small count as a number to divide by.
#[expect(clippy::cast_precision_loss, reason = "far below 2^24")]
fn number(count: usize) -> f32 {
    count as f32
}

/// The similarities of the closest faces of a person, one for each moment.
#[derive(Default)]
struct Closest(Vec<(f32, Moment)>);

impl Closest {
    fn add(&mut self, similarity: f32, moment: Moment) {
        if let Some(known) = self.0.iter_mut().find(|(_, known)| *known == moment) {
            known.0 = known.0.max(similarity);
        } else {
            self.0.push((similarity, moment));
        }
        self.0.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.0.truncate(CLOSEST);
    }

    /// None without any face.
    fn mean(&self) -> Option<f32> {
        (!self.0.is_empty())
            .then(|| self.0.iter().map(|(similarity, _)| similarity).sum::<f32>() / number(self.0.len()))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use uuid::Uuid;

    use super::{Basis, Face, Found, Moment, Rules, alike, group};

    /// A vector of length one with a share of each of `kinds`, and the rest along a direction of its own, so the cosine
    /// of two is the sum of the products of the shares they have in common.
    fn vector(kinds: &[(usize, f32)], differs: usize) -> Vec<i8> {
        let mut vector = vec![0.0_f32; 40];
        for &(kind, own) in kinds {
            vector[kind] = own;
        }
        let rest = 1.0 - vector.iter().map(|value| value * value).sum::<f32>();
        vector[8 + differs] = rest.max(0.0).sqrt();
        crate::vectors::quantise(&vector).0
    }

    /// The `minute`-th face of a library, of a photo of its own, alike others of `kind` with a cosine of 0.64.
    fn face(kind: usize, minute: usize) -> Face {
        with(&[(kind, 0.8)], minute)
    }

    fn with(kinds: &[(usize, f32)], minute: usize) -> Face {
        Face {
            id: Uuid::now_v7(),
            asset: Uuid::now_v7(),
            moment: Moment::Minute(i64::try_from(minute).expect("small")),
            person: None,
            basis: Basis::Found,
            clear: true,
            pending: true,
            vector: vector(kinds, minute),
        }
    }

    fn of(person: Uuid, kind: usize, minute: usize) -> Face {
        Face { person: Some(person), pending: false, ..face(kind, minute) }
    }

    fn people(found: &Found) -> HashMap<Uuid, Uuid> {
        found.joined.iter().copied().collect()
    }

    fn suggestions(found: &Found) -> HashMap<Uuid, Option<Uuid>> {
        found.suggested.iter().copied().collect()
    }

    #[test]
    fn faces_alike_from_enough_moments_are_a_person_and_strangers_wait() {
        let faces = vec![face(0, 0), face(1, 1), face(0, 2), face(1, 3), face(0, 4), face(2, 5), face(1, 6)];
        let ids: Vec<Uuid> = faces.iter().map(|face| face.id).collect();

        let found = group(faces, Rules::default());

        let people = people(&found);
        assert_eq!(found.people.len(), 2);
        assert_eq!(people.len(), 6);
        assert!(people[&ids[0]] == people[&ids[2]] && people[&ids[2]] == people[&ids[4]]);
        assert!(people[&ids[1]] == people[&ids[3]] && people[&ids[3]] == people[&ids[6]]);
        assert_ne!(people[&ids[0]], people[&ids[1]]);
        assert_eq!(found.suggested, [(ids[5], None)]);
    }

    #[test]
    fn a_burst_or_two_photos_do_not_make_a_person() {
        let burst = vec![face(0, 7), face(0, 7), face(0, 7), face(0, 8)];
        let mut same_minute = burst;
        for (index, face) in same_minute.iter_mut().enumerate() {
            face.vector = vector(&[(0, 0.8)], index);
        }
        assert_eq!(group(same_minute, Rules::default()).people.len(), 0);

        let mut blurred = vec![face(0, 0), face(0, 1), face(0, 2), face(0, 3)];
        blurred[0].clear = false;
        blurred[1].clear = false;
        let found = group(blurred, Rules::default());
        assert_eq!(found.people.len(), 0, "only clear faces found one");
    }

    #[test]
    fn a_new_face_joins_the_person_and_unclear_ones_never_speak_for_them() {
        let anna = Uuid::now_v7();
        let mut library = vec![of(anna, 0, 0), of(anna, 0, 1), of(anna, 0, 2), face(0, 3), face(1, 4)];
        library[3].clear = false;
        let (alike, other) = (library[3].id, library[4].id);

        let found = group(library, Rules::default());

        assert_eq!(found.joined, [(alike, anna)]);
        assert_eq!(found.suggested, [(other, None)]);

        let mut unclear = vec![of(anna, 0, 0), of(anna, 0, 1), face(0, 2)];
        unclear[0].clear = false;
        unclear[1].clear = false;
        assert_eq!(group(unclear, Rules::default()).joined, []);
    }

    #[test]
    fn a_less_alike_face_is_suggested_and_one_between_two_people_joins_neither() {
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        let mut library: Vec<Face> = (0..3).map(|minute| of(anna, 0, minute)).collect();
        library.extend((3..6).map(|minute| of(ben, 1, minute)));
        let unsure = with(&[(0, 0.45)], 6);
        let between = with(&[(0, 0.6), (1, 0.62)], 7);
        let (unsure_id, between_id) = (unsure.id, between.id);
        library.extend([unsure, between]);

        let found = group(library, Rules::default());

        assert_eq!(found.joined, []);
        assert_eq!(suggestions(&found), HashMap::from([(unsure_id, Some(anna)), (between_id, Some(ben))]));
    }

    #[test]
    fn nobody_is_in_a_photo_twice_and_a_twin_is_not_the_next_one_alike() {
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        let mut library: Vec<Face> = (0..3).map(|minute| of(anna, 0, minute)).collect();
        library.extend((3..6).map(|minute| of(ben, 1, minute)));
        // Much like Anna, who is in the photo already, and a little less like Ben.
        let twin = with(&[(0, 0.75), (1, 0.65)], 7);
        let (id, asset) = (twin.id, twin.asset);
        library.push(twin);
        let present = HashMap::from([(asset, vec![(Uuid::now_v7(), anna)])]);

        let found = group(library.clone(), Rules { present, ..Rules::default() });
        assert_eq!(found.joined, []);
        assert_eq!(suggestions(&found), HashMap::from([(id, Some(ben))]));

        let rejected = HashSet::from([(id, anna)]);
        let found = group(library, Rules { rejected, ..Rules::default() });
        assert_eq!(found.joined, [(id, ben)], "a user said it is not Anna, so she is no rival");
    }

    #[test]
    fn a_rejected_face_never_joins_the_person_again() {
        let anna = Uuid::now_v7();
        let library = vec![of(anna, 0, 0), of(anna, 0, 1), of(anna, 0, 2), face(0, 3)];
        let id = library[3].id;

        let found = group(library, Rules { rejected: HashSet::from([(id, anna)]), ..Rules::default() });

        assert_eq!((found.joined, found.suggested), (vec![], vec![(id, None)]));
    }

    #[test]
    fn an_unclear_face_has_to_be_more_alike_to_join() {
        let anna = Uuid::now_v7();
        let mut library: Vec<Face> = (0..3).map(|minute| of(anna, 0, minute)).collect();
        // 0.56 to each of Anna's: enough for a clear face only.
        library.extend([with(&[(0, 0.7)], 3), Face { clear: false, ..with(&[(0, 0.7)], 4) }]);
        let (clear, unclear) = (library[3].id, library[4].id);

        let found = group(library, Rules::default());

        assert_eq!((found.joined, found.suggested), (vec![(clear, anna)], vec![(unclear, Some(anna))]));
    }

    fn doubted(person: Uuid, kinds: &[(usize, f32)], minute: usize) -> Face {
        Face { person: Some(person), pending: false, basis: Basis::Doubted, ..with(kinds, minute) }
    }

    fn confirmed(person: Uuid, kinds: &[(usize, f32)], minute: usize) -> Face {
        Face { basis: Basis::Confirmed, ..doubted(person, kinds, minute) }
    }

    /// Two siblings: 0.64 among the faces of each, 0.41 between the two.
    const ANNA: &[(usize, f32)] = &[(0, 0.64), (1, 0.48)];
    const BEN: &[(usize, f32)] = &[(0, 0.64), (2, 0.48)];

    #[test]
    fn a_refused_face_takes_those_like_it_along_and_they_become_somebody_else() {
        let anna = Uuid::now_v7();
        let mut library = vec![confirmed(anna, ANNA, 0)];
        library.extend((1..6).map(|minute| doubted(anna, ANNA, minute)));
        library.extend((6..11).map(|minute| doubted(anna, BEN, minute)));
        library.push(Face { pending: false, ..with(BEN, 11) });
        let ids: Vec<Uuid> = library.iter().map(|face| face.id).collect();

        let unquestioned = group(library.clone(), Rules::default());
        assert_eq!((unquestioned.kept.len(), unquestioned.lost.len()), (10, 0), "they hold each other up");

        let rejected = HashSet::from([(ids[11], anna)]);
        let found = group(library, Rules { rejected, ..Rules::default() });

        assert_eq!(found.kept, ids[1..6]);
        assert_eq!(found.lost, ids[6..11].iter().map(|&id| (id, anna)).collect::<Vec<_>>());
        let [ben] = found.people[..] else { panic!("one new person: {:?}", found.people) };
        assert_eq!(people(&found), ids[6..12].iter().map(|&id| (id, ben)).collect());
        assert_eq!(found.suggested, []);
    }

    #[test]
    fn faces_like_a_refused_one_are_asked_about_when_they_are_too_few_for_a_person() {
        let anna = Uuid::now_v7();
        let library = vec![
            confirmed(anna, ANNA, 0),
            of(anna, 0, 1),
            doubted(anna, BEN, 2),
            Face { pending: false, ..with(BEN, 3) },
        ];
        let (like_it, refused) = (library[2].id, library[3].id);

        let found = group(library, Rules { rejected: HashSet::from([(refused, anna)]), ..Rules::default() });

        assert_eq!(suggestions(&found)[&like_it], Some(anna));
        assert_eq!((found.kept.len(), found.lost), (0, vec![(like_it, anna)]));
    }

    #[test]
    fn a_face_still_like_somebody_with_a_name_founds_nobody_new_but_is_asked_about() {
        let anna = Uuid::now_v7();
        let mut library: Vec<Face> = (0..3).map(|minute| confirmed(anna, ANNA, minute)).collect();
        // 0.54 to Anna and 0.64 to the refused one.
        library.extend((3..7).map(|minute| doubted(anna, &[(0, 0.7), (1, 0.2), (2, 0.4)], minute)));
        library.push(Face { pending: false, ..with(&[(0, 0.7), (2, 0.55)], 7) });
        let ids: Vec<Uuid> = library.iter().map(|face| face.id).collect();
        let rejected = HashSet::from([(ids[7], anna)]);

        let unnamed = group(library.clone(), Rules { rejected: rejected.clone(), ..Rules::default() });
        assert_eq!((unnamed.people.len(), unnamed.joined.len()), (1, 5));

        let rules = |named| Rules { rejected: rejected.clone(), named, ..Rules::default() };
        let asked = |whom| -> HashMap<Uuid, Option<Uuid>> { ids[3..7].iter().map(|&id| (id, Some(whom))).collect() };
        let found = group(library.clone(), rules(HashSet::from([anna])));
        assert_eq!(suggestions(&found), asked(anna));
        assert_eq!((found.people, found.lost.len()), (vec![], 4));

        // Somebody else who is only a little closer, 0.63, does not get them either.
        let ben = Uuid::now_v7();
        library.extend(
            (8..11)
                .map(|minute| of(ben, 0, minute))
                .map(|face| Face { vector: vector(&[(0, 0.7), (2, 0.35)], 12), ..face }),
        );
        let found = group(library.clone(), rules(HashSet::from([anna])));
        assert_eq!((suggestions(&found), found.joined), (asked(anna), vec![]));
        let found = group(library, rules(HashSet::from([anna, ben])));
        assert_eq!((suggestions(&found), found.joined), (asked(ben), vec![]), "of two with a name the closer one");
    }

    #[test]
    fn a_new_face_like_a_refused_one_does_not_join() {
        let anna = Uuid::now_v7();
        let mut library: Vec<Face> = (0..3).map(|minute| confirmed(anna, ANNA, minute)).collect();
        // Rather Ben, but close enough to Anna to join her.
        library.push(with(&[(0, 0.7), (1, 0.2), (2, 0.48)], 3));
        library.push(Face { pending: false, ..with(BEN, 4) });
        let (new, refused) = (library[3].id, library[4].id);
        assert_eq!(group(library.clone(), Rules::default()).joined, [(new, anna)]);

        let found = group(library, Rules { rejected: HashSet::from([(refused, anna)]), ..Rules::default() });

        assert_eq!((found.joined, found.suggested), (vec![], vec![(new, Some(anna))]));
    }

    #[test]
    fn a_doubted_face_goes_to_whom_it_is_clearly_closer() {
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        let mut library: Vec<Face> = (0..3).map(|minute| of(anna, 0, minute)).collect();
        library.extend((3..6).map(|minute| of(ben, 1, minute)));
        library.push(doubted(anna, &[(1, 0.8)], 6));
        let id = library[6].id;
        let photo = library[6].asset;
        let present = HashMap::from([(photo, vec![(id, anna)])]);

        let found = group(library, Rules { present, ..Rules::default() });

        assert_eq!((found.lost, found.joined, found.kept), (vec![(id, anna)], vec![(id, ben)], vec![]));
    }

    #[test]
    fn between_two_people_with_names_a_doubted_face_is_asked_about() {
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        let mut library: Vec<Face> = (0..3).map(|minute| of(anna, 0, minute)).collect();
        library.extend((3..6).map(|minute| of(ben, 1, minute)));
        library.push(doubted(anna, &[(0, 0.7), (1, 0.68)], 6));
        let (id, photo) = (library[6].id, library[6].asset);
        let run = |rules| {
            let found = group(library.clone(), rules);
            (found.kept, found.lost, found.suggested)
        };
        let stays = (vec![id], vec![], vec![]);
        let asked = (vec![], vec![(id, anna)], vec![(id, Some(anna))]);

        assert_eq!(run(Rules::default()), stays, "the two may be one person");
        assert_eq!(run(Rules { named: HashSet::from([anna]), ..Rules::default() }), stays);
        let named = HashSet::from([anna, ben]);
        assert_eq!(run(Rules { named: named.clone(), ..Rules::default() }), asked);
        let present = HashMap::from([(photo, vec![(id, anna), (Uuid::now_v7(), ben)])]);
        assert_eq!(run(Rules { named, present, ..Rules::default() }), stays, "the photo shows Ben beside");
    }

    #[test]
    fn a_person_split_in_two_much_alike_keeps_the_rest() {
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        let mut library: Vec<Face> = (0..3).map(|minute| doubted(anna, ANNA, minute)).collect();
        library.extend((3..6).map(|minute| confirmed(ben, ANNA, minute)));
        let ids: Vec<Uuid> = library.iter().map(|face| face.id).collect();
        let rejected = ids[3..].iter().map(|&id| (id, anna)).collect();
        let apart = HashSet::from([(anna.min(ben), anna.max(ben))]);

        let found = group(library, Rules { rejected, apart, ..Rules::default() });

        assert_eq!((found.kept, found.lost), (ids[..3].to_vec(), vec![]));
    }

    #[test]
    fn a_doubted_face_with_nothing_to_compare_with_stays() {
        let (anna, ben) = (Uuid::now_v7(), Uuid::now_v7());
        let library = vec![doubted(anna, ANNA, 0), of(ben, 5, 1)];
        let id = library[0].id;

        let found = group(library, Rules::default());

        assert_eq!((found.kept, found.lost), (vec![id], vec![]));
    }

    #[test]
    fn faces_that_only_held_each_other_up_go_one_after_the_other() {
        let anna = Uuid::now_v7();
        // Each is close to its neighbours only, and nobody to the confirmed one.
        let mut library = vec![confirmed(anna, &[(7, 0.8)], 0)];
        library.push(doubted(anna, &[(0, 0.75), (1, 0.4)], 1));
        library.push(doubted(anna, &[(1, 0.75), (2, 0.4)], 2));
        library.push(doubted(anna, &[(7, 0.8)], 3));
        let near = library[3].id;

        let found = group(library, Rules::default());

        assert_eq!(found.kept, [near]);
        assert_eq!(found.lost.len(), 2);
        assert_eq!(found.joined, []);
    }

    #[test]
    fn a_face_given_to_someone_has_the_waiting_ones_looked_at_again() {
        let anna = Uuid::now_v7();
        let mut named = of(anna, 0, 0);
        named.pending = true;
        let mut waiting = vec![face(0, 1), face(1, 2)];
        for face in &mut waiting {
            face.pending = false;
        }
        let (alike, id) = (waiting[0].id, named.id);
        let library = [vec![named], waiting].concat();

        let found = group(library, Rules::default());

        assert_eq!((found.seen, found.joined, found.suggested), (vec![id], vec![(alike, anna)], vec![]));
    }

    #[test]
    fn two_people_much_alike_are_suggested_as_one_unless_kept_apart() {
        let mut ids = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
        ids.sort();
        let [anna, also_anna, ben] = ids;
        let mut library: Vec<Face> = (0..3).map(|minute| of(anna, 0, minute)).collect();
        library.extend((3..6).map(|minute| of(also_anna, 0, minute)));
        library.extend((6..9).map(|minute| of(ben, 1, minute)));

        let found = group(library.clone(), Rules::default());
        let pairs: Vec<(Uuid, Uuid)> = found.alike.iter().map(|(one, other, _)| (*one, *other)).collect();
        assert_eq!(pairs, [(anna, also_anna)]);
        assert_eq!((found.joined, found.people), (vec![], vec![]), "a user decides");

        let apart = HashSet::from([(anna, also_anna)]);
        assert_eq!(group(library, Rules { apart, ..Rules::default() }).alike, []);
    }

    #[test]
    fn faces_of_another_length_and_empty_ones_are_nobody() {
        assert_eq!(group(Vec::new(), Rules::default()), Found::default());
        let mut faces = vec![face(0, 0), face(0, 1), face(0, 2)];
        faces[1].vector = vec![0; 40];
        faces[2].vector.pop();
        let found = group(faces, Rules::default());
        assert_eq!((found.people.len(), found.suggested.len()), (0, 2));
        assert!(!alike(&[1, 2], &[1, 2, 3]));
        assert!(alike(&[1, 2], &[2, 4]));
        assert!(!alike(&[0, 0], &[0, 0]));
    }
}
