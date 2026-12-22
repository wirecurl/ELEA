//! Level 3 of duplicates: the same photo in different files, found by perceptual hash, capture time and aspect ratio,
//! and only ever suggested. [`matches`] decides whether two assets are such a pair, [`rank`] which of a group to
//! keep, and the choices tell where a group disagrees on caption or capture time.
//!
//! The thresholds were tuned against the corpus in `jobs::duplicates`, false positives first: a recompressed, resized
//! or stripped copy and a HEIC with its JPEG are 0 to 2 bits apart and render the same colours, while frames of a
//! burst and shots seconds apart are just as close in hash and are told apart only by their time and camera ids.

use std::cmp::Ordering;

use elea_media::{MediaKind, PerceptualHash};
use elea_protocol::{CaptureSource, KeepReason};
use uuid::Uuid;

/// The most bits two photos taken at the same moment may differ in; a crop of 2 % is 6 to 8 bits away.
pub const TIMED_DISTANCE: u32 = 4;
/// The most bits two photos may differ in when one has no capture time in its metadata, as messengers strip it.
pub const UNTIMED_DISTANCE: u32 = 3;
/// The largest mean difference of the thumbhash renderings, 0 to 255: copies stay below 2, colour and exposure edits
/// and the frames of a bracket are above 13.
const COLOUR_DIFFERENCE: f32 = 6.0;
/// The largest difference of the aspect ratios as a natural logarithm, about 2 %, which rounding a resize stays in.
const ASPECT_DIFFERENCE: f64 = 0.02;
/// The largest difference of two videos' durations; re-encoding moves it by a frame or an audio packet.
const DURATION_DIFFERENCE_MS: u64 = 200;
/// The colours of a thumbhash are compared on a grid of this many cells per side.
const GRID: usize = 8;

/// A capture time from an asset's metadata: local wall-clock seconds, nanoseconds and, when known, the offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub local: i64,
    pub nanos: u32,
    pub offset: Option<i32>,
}

impl Moment {
    /// Whether both name the same instant: in UTC when both know their offset, else on the wall clock, to the
    /// millisecond when both have subseconds, which copies often drop.
    #[must_use]
    pub fn same(self, other: Self) -> bool {
        let seconds = match (self.offset, other.offset) {
            (Some(own), Some(theirs)) => self.local - i64::from(own) == other.local - i64::from(theirs),
            _ => self.local == other.local,
        };
        seconds && (self.nanos == 0 || other.nanos == 0 || self.nanos / 1_000_000 == other.nanos / 1_000_000)
    }
}

/// What tells one exposure from another in the metadata of an asset's primary file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shot {
    /// The camera's serial number, else its make and model.
    pub camera: Option<String>,
    pub image_number: Option<String>,
    pub image_unique_id: Option<String>,
    /// The Live Photo content identifier.
    pub content_id: Option<String>,
}

impl Shot {
    /// Whether both carry an id that differs, so they are separate exposures however alike they look.
    fn differs(&self, other: &Self) -> bool {
        let both_differ = |own: &Option<String>, theirs: &Option<String>| matches!((own, theirs), (Some(own), Some(theirs)) if own != theirs);
        both_differ(&self.image_unique_id, &other.image_unique_id)
            || both_differ(&self.content_id, &other.content_id)
            || (self.camera.is_some()
                && self.camera == other.camera
                && both_differ(&self.image_number, &other.image_number))
    }
}

/// An asset as the finder compares it.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: Uuid,
    pub kind: MediaKind,
    pub phash: PerceptualHash,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u64>,
    /// From the file's metadata; a time the client gave does not count.
    pub moment: Option<Moment>,
    pub burst_id: Option<String>,
    pub stack_id: Option<Uuid>,
    pub primary_sha256: String,
    pub shot: Shot,
    /// The thumbhash rendered on a grid of RGB values.
    pub colours: Option<Vec<f32>>,
}

/// Whether two assets are the same photo or video in different files: the same primary file, or the same kind with a
/// close perceptual hash, the same colours and aspect ratio, the same moment when both know it, and nothing that
/// marks them as separate exposures (the same burst or stack, differing camera ids).
#[must_use]
pub fn matches(a: &Candidate, b: &Candidate) -> bool {
    if a.kind != b.kind {
        return false;
    }
    if a.primary_sha256 == b.primary_sha256 {
        return true;
    }
    if shared(a.stack_id.as_ref(), b.stack_id.as_ref())
        || shared(a.burst_id.as_ref(), b.burst_id.as_ref())
        || a.shot.differs(&b.shot)
    {
        return false;
    }
    if !similar_aspect(a, b) || (a.kind == MediaKind::Video && !similar_duration(a, b)) {
        return false;
    }
    let limit = match (a.moment, b.moment) {
        (Some(own), Some(theirs)) if own.same(theirs) => TIMED_DISTANCE,
        (Some(_), Some(_)) => return false,
        _ => UNTIMED_DISTANCE,
    };
    a.phash.distance(b.phash) <= limit && similar_colours(a, b)
}

fn shared<T: PartialEq>(own: Option<&T>, theirs: Option<&T>) -> bool {
    own.is_some() && own == theirs
}

fn similar_aspect(a: &Candidate, b: &Candidate) -> bool {
    let ratio = |candidate: &Candidate| match (candidate.width, candidate.height) {
        (Some(width), Some(height)) => Some((f64::from(width) / f64::from(height)).ln()),
        _ => None,
    };
    matches!((ratio(a), ratio(b)), (Some(own), Some(theirs)) if (own - theirs).abs() <= ASPECT_DIFFERENCE)
}

fn similar_duration(a: &Candidate, b: &Candidate) -> bool {
    matches!((a.duration_ms, b.duration_ms), (Some(own), Some(theirs)) if own.abs_diff(theirs) <= DURATION_DIFFERENCE_MS)
}

fn similar_colours(a: &Candidate, b: &Candidate) -> bool {
    let (Some(own), Some(theirs)) = (&a.colours, &b.colours) else {
        return false;
    };
    let total: f32 = own.iter().zip(theirs).map(|(own, theirs)| (own - theirs).abs()).sum();
    #[expect(clippy::cast_precision_loss, reason = "the grid has 192 values")]
    let mean = total / own.len() as f32;
    mean <= COLOUR_DIFFERENCE
}

/// The thumbhash rendered and sampled on a fixed grid, so renderings of slightly different sizes compare; `None` when
/// the bytes are not a thumbhash.
#[must_use]
pub fn colours(thumbhash: &[u8]) -> Option<Vec<f32>> {
    let (width, height, rgba) = thumbhash::thumb_hash_to_rgba(thumbhash).ok()?;
    if width == 0 || height == 0 || rgba.len() != width * height * 4 {
        return None;
    }
    let mut grid = Vec::with_capacity(GRID * GRID * 3);
    for row in 0..GRID {
        for column in 0..GRID {
            let (x, y) = (column * width / GRID, row * height / GRID);
            let pixel = (y * width + x) * 4;
            grid.extend(rgba[pixel..pixel + 3].iter().map(|&value| f32::from(value)));
        }
    }
    Some(grid)
}

/// What decides which asset of a group is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quality {
    pub id: Uuid,
    pub pixels: u64,
    /// The asset has a camera RAW.
    pub raw: bool,
    pub mime_type: Option<String>,
    /// How many metadata tags its primary file kept.
    pub metadata_tags: usize,
    /// The size of its primary file in bytes.
    pub size: u64,
    pub created_at: i64,
    /// It is in the shared library, which wins over a personal copy.
    pub shared: bool,
}

/// How original a format is: what a camera writes, then JPEG, then formats that are mostly re-encodings.
fn format_tier(quality: &Quality) -> u8 {
    if quality.raw {
        return 0;
    }
    match quality.mime_type.as_deref() {
        Some("image/heic" | "image/heif" | "image/avif" | "image/png" | "image/tiff" | "video/quicktime") => 0,
        Some("image/jpeg" | "video/mp4") => 1,
        _ => 2,
    }
}

/// Orders best first: the shared library's asset in a personal copy, then most pixels, the more original format, more
/// metadata, the larger file, and the one that arrived first.
fn compare(a: &Quality, b: &Quality) -> Ordering {
    b.shared
        .cmp(&a.shared)
        .then(b.pixels.cmp(&a.pixels))
        .then(format_tier(a).cmp(&format_tier(b)))
        .then(b.metadata_tags.cmp(&a.metadata_tags))
        .then(b.size.cmp(&a.size))
        .then(a.created_at.cmp(&b.created_at))
        .then(a.id.cmp(&b.id))
}

/// Sorts a group best first and tells why the first one is kept.
pub fn rank(group: &mut [Quality]) -> KeepReason {
    group.sort_by(compare);
    let [best, second, ..] = group else {
        return KeepReason::ArrivedFirst;
    };
    if best.shared != second.shared {
        KeepReason::SharedLibrary
    } else if best.pixels != second.pixels {
        KeepReason::MorePixels
    } else if format_tier(best) != format_tier(second) {
        KeepReason::OriginalFormat
    } else if best.metadata_tags != second.metadata_tags {
        KeepReason::MoreMetadata
    } else if best.size != second.size {
        KeepReason::LargerFile
    } else {
        KeepReason::ArrivedFirst
    }
}

/// What a member of a group says about its caption and capture time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub id: Uuid,
    pub caption: Option<String>,
    pub capture: Option<(Moment, CaptureSource)>,
}

/// When the captions differ, one asset per caption in the order given; empty when there is at most one.
#[must_use]
pub fn caption_choices(group: &[Said]) -> Vec<Uuid> {
    let mut choices: Vec<(&str, Uuid)> = Vec::new();
    for said in group {
        if let Some(caption) = &said.caption
            && !choices.iter().any(|(known, _)| known == caption)
        {
            choices.push((caption, said.id));
        }
    }
    if choices.len() > 1 { choices.into_iter().map(|(_, id)| id).collect() } else { Vec::new() }
}

/// The caption a merge keeps when there is exactly one.
#[must_use]
pub fn agreed_caption(group: &[Said]) -> Option<Uuid> {
    let first = group.iter().find(|said| said.caption.is_some())?;
    group.iter().all(|said| said.caption.is_none() || said.caption == first.caption).then_some(first.id)
}

/// The capture times a merge picks from, as classes of the same moment, each led by its best-sourced member: the
/// times from metadata, or when none has one, the times clients gave.
fn capture_classes(group: &[Said]) -> Vec<Vec<(Uuid, Moment, CaptureSource)>> {
    let source_rank = |source: CaptureSource| match source {
        CaptureSource::Offset => 0,
        CaptureSource::Gps => 1,
        CaptureSource::Local => 2,
        CaptureSource::Client => 3,
    };
    let mut captures: Vec<_> =
        group.iter().filter_map(|said| said.capture.map(|(moment, source)| (said.id, moment, source))).collect();
    if captures.iter().any(|(_, _, source)| *source != CaptureSource::Client) {
        captures.retain(|(_, _, source)| *source != CaptureSource::Client);
    }
    let mut classes: Vec<Vec<(Uuid, Moment, CaptureSource)>> = Vec::new();
    for capture in captures {
        match classes.iter_mut().find(|class| class[0].1.same(capture.1)) {
            Some(class) => class.push(capture),
            None => classes.push(vec![capture]),
        }
    }
    for class in &mut classes {
        class.sort_by_key(|(_, _, source)| source_rank(*source));
    }
    classes
}

/// When the capture times differ, one asset per time, each the best-sourced of those with it; empty when they agree.
#[must_use]
pub fn capture_choices(group: &[Said]) -> Vec<Uuid> {
    let classes = capture_classes(group);
    if classes.len() > 1 { classes.iter().map(|class| class[0].0).collect() } else { Vec::new() }
}

/// The asset whose capture time a merge keeps when the times agree: the one with the best source.
#[must_use]
pub fn agreed_capture(group: &[Said]) -> Option<Uuid> {
    match capture_classes(group).as_slice() {
        [class] => Some(class[0].0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(phash: u64) -> Candidate {
        Candidate {
            id: Uuid::now_v7(),
            kind: MediaKind::Image,
            phash: PerceptualHash(phash),
            width: Some(4032),
            height: Some(3024),
            duration_ms: None,
            moment: Some(Moment { local: 1_714_564_800, nanos: 0, offset: Some(7200) }),
            burst_id: None,
            stack_id: None,
            primary_sha256: Uuid::now_v7().to_string(),
            shot: Shot::default(),
            colours: Some(vec![100.0; GRID * GRID * 3]),
        }
    }

    #[test]
    fn a_close_hash_at_the_same_moment_matches() {
        let original = candidate(0);
        let copy = Candidate { phash: PerceptualHash(0b1111), width: Some(1600), height: Some(1200), ..candidate(0) };
        let far = Candidate { phash: PerceptualHash(0b1_1111), ..candidate(0) };

        assert!(matches(&original, &copy));
        assert!(matches(&copy, &original), "symmetric");
        assert!(!matches(&original, &far), "5 bits apart");
    }

    #[test]
    fn without_a_capture_time_the_hash_must_be_closer() {
        let original = candidate(0);
        let stripped = Candidate { moment: None, phash: PerceptualHash(0b111), ..candidate(0) };
        let further = Candidate { moment: None, phash: PerceptualHash(0b1111), ..candidate(0) };

        assert!(matches(&original, &stripped));
        assert!(!matches(&original, &further));
    }

    #[test]
    fn moments_compare_in_utc_when_both_know_their_offset_and_by_milliseconds_when_both_have_them() {
        let at = |local: i64, nanos: u32, offset: Option<i32>| Moment { local, nanos, offset };

        assert!(at(7200, 0, Some(7200)).same(at(0, 0, Some(0))), "the same instant in two zones");
        assert!(at(100, 0, None).same(at(100, 0, Some(3600))), "on the wall clock when one has no offset");
        assert!(!at(100, 0, Some(0)).same(at(101, 0, Some(0))), "a second apart");
        assert!(at(100, 512_000_000, None).same(at(100, 0, None)), "a copy that dropped the subseconds");
        assert!(at(100, 512_400_000, None).same(at(100, 512_000_000, None)));
        assert!(!at(100, 512_000_000, None).same(at(100, 513_000_000, None)), "two shots in one second");
    }

    #[test]
    fn separate_exposures_never_match_however_close() {
        let original = candidate(0);
        let later =
            Candidate { moment: Some(Moment { local: 1_714_564_803, nanos: 0, offset: Some(7200) }), ..candidate(0) };
        let burst = |id: &str| Candidate { burst_id: Some(id.to_owned()), ..candidate(0) };
        let stack = Uuid::now_v7();
        let stacked = || Candidate { stack_id: Some(stack), ..candidate(0) };
        let numbered = |number: &str| Candidate {
            shot: Shot { camera: Some("X100".to_owned()), image_number: Some(number.to_owned()), ..Shot::default() },
            ..candidate(0)
        };
        let unique = |id: &str| Candidate {
            shot: Shot { image_unique_id: Some(id.to_owned()), ..Shot::default() },
            ..candidate(0)
        };

        assert!(!matches(&original, &later), "seconds apart");
        assert!(!matches(&burst("a"), &burst("a")));
        assert!(matches(&burst("a"), &burst("b")), "a burst id alone does not tell");
        assert!(!matches(&stacked(), &stacked()));
        assert!(!matches(&numbered("1"), &numbered("2")));
        assert!(matches(&numbered("1"), &numbered("1")));
        assert!(matches(&numbered("1"), &original), "a copy that lost the number");
        assert!(!matches(&unique("a"), &unique("b")));
    }

    #[test]
    fn the_same_file_matches_regardless_of_everything_else() {
        let original = Candidate { burst_id: Some("a".to_owned()), ..candidate(0) };
        let moved = Candidate {
            primary_sha256: original.primary_sha256.clone(),
            phash: PerceptualHash(u64::MAX),
            ..original.clone()
        };
        let video = Candidate { kind: MediaKind::Video, ..moved.clone() };

        assert!(matches(&original, &moved));
        assert!(!matches(&original, &video), "never across kinds");
    }

    #[test]
    fn aspect_ratio_colours_and_duration_must_agree() {
        let original = candidate(0);
        let cropped = Candidate { width: Some(4032), height: Some(2268), ..candidate(0) };
        let unknown = Candidate { width: None, ..candidate(0) };
        let graded = Candidate { colours: Some(vec![107.0; GRID * GRID * 3]), ..candidate(0) };
        let faded = Candidate { colours: Some(vec![105.0; GRID * GRID * 3]), ..candidate(0) };
        let video = |duration_ms| Candidate { kind: MediaKind::Video, duration_ms: Some(duration_ms), ..candidate(0) };

        assert!(!matches(&original, &cropped));
        assert!(!matches(&original, &unknown));
        assert!(!matches(&original, &graded));
        assert!(matches(&original, &faded));
        assert!(matches(&video(10_000), &video(10_200)));
        assert!(!matches(&video(10_000), &video(10_201)), "trimmed");
    }

    #[test]
    fn colours_sample_a_thumbhash_on_the_grid() {
        let rgba: Vec<u8> = (0..16 * 12).flat_map(|_| [200, 40, 40, 255]).collect();
        let hash = thumbhash::rgba_to_thumb_hash(16, 12, &rgba);

        let grid = colours(&hash).expect("a thumbhash");

        assert_eq!(grid.len(), GRID * GRID * 3);
        assert!(grid[0] > 150.0 && grid[1] < 90.0, "{:?}", &grid[..3]);
        assert_eq!(colours(&[]), None);
    }
    fn quality(pixels: u64, mime_type: &str) -> Quality {
        Quality {
            id: Uuid::now_v7(),
            pixels,
            raw: false,
            mime_type: Some(mime_type.to_owned()),
            metadata_tags: 100,
            size: 1_000_000,
            created_at: 10,
            shared: false,
        }
    }

    #[test]
    fn the_kept_asset_has_the_most_pixels_then_the_most_original_format() {
        let mut group = [quality(100, "image/jpeg"), quality(200, "image/webp")];
        assert_eq!(rank(&mut group), KeepReason::MorePixels);
        assert_eq!(group[0].mime_type.as_deref(), Some("image/webp"));

        let mut group = [quality(100, "image/webp"), quality(100, "image/jpeg"), quality(100, "image/heic")];
        assert_eq!(rank(&mut group), KeepReason::OriginalFormat);
        let order: Vec<_> = group.iter().map(|quality| quality.mime_type.clone().unwrap_or_default()).collect();
        assert_eq!(order, ["image/heic", "image/jpeg", "image/webp"]);

        let mut group = [quality(100, "image/jpeg"), Quality { raw: true, ..quality(100, "image/jpeg") }];
        assert_eq!(rank(&mut group), KeepReason::OriginalFormat);
        assert!(group[0].raw);
    }

    #[test]
    fn ties_go_to_more_metadata_the_larger_file_and_the_first_to_arrive() {
        let stripped = Quality { metadata_tags: 10, ..quality(100, "image/jpeg") };
        let mut group = [stripped, quality(100, "image/jpeg")];
        assert_eq!(rank(&mut group), KeepReason::MoreMetadata);
        assert_eq!(group[0].metadata_tags, 100);

        let mut group = [quality(100, "image/jpeg"), Quality { size: 2_000_000, ..quality(100, "image/jpeg") }];
        assert_eq!(rank(&mut group), KeepReason::LargerFile);
        assert_eq!(group[0].size, 2_000_000);

        let mut group = [Quality { created_at: 20, ..quality(100, "image/jpeg") }, quality(100, "image/jpeg")];
        assert_eq!(rank(&mut group), KeepReason::ArrivedFirst);
        assert_eq!(group[0].created_at, 10);
    }

    #[test]
    fn the_shared_librarys_asset_stays_over_a_personal_copy() {
        let mut group = [quality(200, "image/heic"), Quality { shared: true, ..quality(100, "image/jpeg") }];
        assert_eq!(rank(&mut group), KeepReason::SharedLibrary);
        assert!(group[0].shared);
    }

    fn said(caption: Option<&str>, capture: Option<(i64, Option<i32>, CaptureSource)>) -> Said {
        Said {
            id: Uuid::now_v7(),
            caption: caption.map(str::to_owned),
            capture: capture.map(|(local, offset, source)| (Moment { local, nanos: 0, offset }, source)),
        }
    }

    #[test]
    fn differing_captions_are_offered_once_each_and_a_single_one_is_kept() {
        let group = [said(Some("Lake"), None), said(None, None), said(Some("Lake"), None), said(Some("Sea"), None)];
        assert_eq!(caption_choices(&group), [group[0].id, group[3].id]);

        let agreeing = [said(None, None), said(Some("Lake"), None), said(Some("Lake"), None)];
        assert_eq!(caption_choices(&agreeing), Vec::<Uuid>::new());
        assert_eq!(agreed_caption(&agreeing), Some(agreeing[1].id));
        assert_eq!(agreed_caption(&[said(None, None)]), None);
    }

    #[test]
    fn capture_times_from_metadata_win_over_those_clients_gave_and_the_best_source_is_kept() {
        let local = said(None, Some((7200, None, CaptureSource::Local)));
        let offset = said(None, Some((7200, Some(3600), CaptureSource::Offset)));
        let client = said(None, Some((99_999, Some(0), CaptureSource::Client)));
        let group = [local.clone(), client.clone(), offset.clone()];
        assert_eq!(
            capture_choices(&group),
            Vec::<Uuid>::new(),
            "the client's time does not count against the metadata"
        );

        let other = said(None, Some((9000, None, CaptureSource::Gps)));
        assert_eq!(capture_choices(&[local.clone(), other.clone(), offset.clone()]), [offset.id, other.id]);

        let second_client = said(None, Some((5, Some(0), CaptureSource::Client)));
        assert_eq!(capture_choices(&[client.clone(), second_client.clone()]), [client.id, second_client.id]);
        assert_eq!(agreed_capture(&[local.clone(), other]), None);
        assert_eq!(agreed_capture(&[said(None, None), client.clone()]), Some(client.id));
        assert_eq!(agreed_capture(&[said(None, None)]), None);
    }
}
