//! A part of a video as a file of its own: copied as it was recorded where that is possible, else encoded anew by
//! [`Media::transcode`].
//!
//! A copy can only begin at a key frame. ffmpeg copies from the one before the chosen start and hides what comes too
//! early behind an edit list, where any program finds it again. So a copy made here begins at the next key frame
//! instead, everything outside the part is dropped packet by packet, and what is in the file is compared with what
//! should be before anybody gets it.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use jiff::SignedDuration;
use jiff::civil::DateTime;
use jiff::tz::Offset;

use crate::Media;
use crate::confine::Reach;
use crate::error::{Error, Tool};
use crate::files::{ffmpeg_file, persist, private, regular_file};
use crate::process::Run;
use crate::render::strings;
use crate::video::{AudioCodec, Container, Probe, VideoCodec};

/// Phones and cameras set a key frame about every second. A copy may begin later than chosen by as much and no more.
const MAX_DELAY: i64 = 1_200_000;
/// The copy may lack this part of what was chosen, as one in so many.
const MAX_LOSS: i64 = 5;
/// Timestamps are rounded on the way through ffmpeg, but never by as much. Frames lie further apart.
const ROUNDING: i64 = 500;
/// A listing reads the index of the file, a copy most of its bytes, maybe from a slow disk.
const LIST_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const COPY_TIMEOUT: Duration = Duration::from_secs(2 * 3600);

/// The part of a video from `start` to `end`, counted as it plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cut {
    pub start: Duration,
    pub end: Duration,
}

impl Cut {
    #[must_use]
    pub fn length(&self) -> Duration {
        self.end.saturating_sub(self.start)
    }
}

/// When a video was recorded, the one thing a copy tells about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    pub local: DateTime,
    pub offset: Option<Offset>,
}

/// What a copy of the original can hold. The type of the file goes by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyFormat {
    Mp4,
    /// For codecs that few programs expect in an MP4, such as `ProRes` and sound that is not compressed.
    QuickTime,
}

impl CopyFormat {
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::QuickTime => "mov",
        }
    }

    #[must_use]
    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::QuickTime => "video/quicktime",
        }
    }
}

impl Probe {
    /// The kind of file a copy of a part becomes.
    #[must_use]
    pub fn copy_format(&self) -> CopyFormat {
        let common = !matches!(self.video_codec, VideoCodec::Other(_))
            && matches!(self.audio_codec, None | Some(AudioCodec::Aac | AudioCodec::Mp3 | AudioCodec::Opus));
        if common { CopyFormat::Mp4 } else { CopyFormat::QuickTime }
    }
}

impl Media {
    /// How much later than `cut` a copy of that part begins; `None` when it cannot be copied or too little of it can.
    pub async fn copy_delay(&self, source: &Path, probe: &Probe, cut: Cut) -> Result<Option<Duration>, Error> {
        let source = regular_file(source).await?;
        let part = self.part(&source, probe, cut).await?;
        Ok(part.map(|part| micros(part.key - part.start)))
    }

    /// Copies what can be copied of `cut` without its beginning and its end, with the time of the recording and nothing
    /// else that the metadata of the original tells, nor any track but the picture and the sound. Returns whether it
    /// did: not when [`copy_delay`](Self::copy_delay) finds nothing. Fails with [`Error::Output`] when anything else
    /// came out.
    pub async fn copy_part(
        &self,
        source: &Path,
        probe: &Probe,
        cut: Cut,
        recorded: Option<Recorded>,
        destination: &Path,
    ) -> Result<bool, Error> {
        let source = regular_file(source).await?;
        let Some(part) = self.part(&source, probe, cut).await? else { return Ok(false) };
        let work = self.work_dir()?;
        let output = work.path().join("copy");
        let mut filters = strings(&["-bsf:v", &part.picture_filter()]);
        if part.sound.is_empty() {
            filters.push("-an".into());
        } else {
            filters.extend(strings(&["-bsf:a", &part.sound_filter()]));
        }
        let told = recorded.map(Recorded::options).unwrap_or_default();
        self.copy(&source, part.key + 1, filters, told, probe.copy_format(), &output).await?;
        let picture = self.packets(&output, Stream::Picture, true).await?;
        let sound = self.packets(&output, Stream::Sound, true).await?;
        if !part.is_all_in(&picture, &sound) {
            let message = "the copy holds something else than the part of the video".into();
            return Err(Error::Output { tool: Tool::Ffmpeg, message });
        }
        persist(&output, destination, private()).await?;
        Ok(true)
    }

    /// Copies the whole of a video that [`trim`](Self::trim) made and writes into it when it was recorded.
    pub async fn stamp(&self, source: &Path, recorded: Option<Recorded>, destination: &Path) -> Result<(), Error> {
        let source = regular_file(source).await?;
        let work = self.work_dir()?;
        let output = work.path().join("copy");
        let told = recorded.map(Recorded::options).unwrap_or_default();
        self.copy(&source, 0, Vec::new(), told, CopyFormat::Mp4, &output).await?;
        persist(&output, destination, private()).await
    }

    /// Copies the picture and the sound from `from` on, through `filters`, with nothing but `told` about them.
    pub(crate) async fn copy(
        &self,
        source: &Path,
        from: i64,
        filters: Vec<OsString>,
        told: Vec<OsString>,
        format: CopyFormat,
        output: &Path,
    ) -> Result<(), Error> {
        let mut args = strings(&["-nostdin", "-hide_banner", "-loglevel", "error", "-ss", &seconds(from), "-i"]);
        args.push(ffmpeg_file(source));
        args.extend(strings(&["-map", "0:V:0", "-map", "0:a:0?", "-c", "copy"]));
        args.extend(strings(&["-map_metadata", "-1", "-map_chapters", "-1"]));
        args.extend(filters);
        args.extend(told);
        // Unofficial is only how ffmpeg calls what tells players of Dolby Vision.
        args.extend(strings(&["-strict", "unofficial", "-movflags", "+faststart+use_metadata_tags", "-y", "-f"]));
        args.push(format.extension().into());
        args.push(ffmpeg_file(output));
        let run = Run {
            tool: Tool::Ffmpeg,
            program: &self.tools.ffmpeg,
            reach: Reach { read: &[source], work: output.parent() },
            args: &args,
            envs: &[],
            nice: 0,
            timeout: COPY_TIMEOUT,
        };
        self.runner.run(run).await.map(drop)
    }

    async fn part(&self, source: &Path, probe: &Probe, cut: Cut) -> Result<Option<Part>, Error> {
        if probe.container != Container::Mp4 {
            return Ok(None);
        }
        let picture = self.packets(source, Stream::Picture, false).await?;
        let sound = self.packets(source, Stream::Sound, false).await?;
        Ok(Part::of(&picture, &sound, cut))
    }

    /// The packets of the picture or the sound in the order they are stored, by the time the file plays them, or with
    /// those that an edit list hides.
    pub(crate) async fn packets(&self, source: &Path, stream: Stream, with_hidden: bool) -> Result<Listing, Error> {
        let mut args = strings(&["-v", "error", "-select_streams", stream.specifier()]);
        args.extend(strings(&[
            "-show_entries",
            "packet=pts,dts,duration,size,flags:stream=time_base:format=start_time",
        ]));
        args.extend(strings(&["-of", "compact"]));
        if with_hidden {
            args.extend(strings(&["-f", "mov", "-ignore_editlist", "1"]));
        }
        args.push(ffmpeg_file(source));
        let run = Run {
            tool: Tool::Ffprobe,
            program: &self.tools.ffprobe,
            reach: Reach { read: &[source], work: None },
            args: &args,
            envs: &[],
            nice: 0,
            timeout: LIST_TIMEOUT,
        };
        let output = self.runner.run(run).await?;
        Listing::parse(&String::from_utf8_lossy(&output))
            .ok_or_else(|| Error::Output { tool: Tool::Ffprobe, message: "unreadable packets".into() })
    }
}

impl Recorded {
    pub(crate) fn options(self) -> Vec<OsString> {
        let Self { local, offset } = self;
        let local = local.round(jiff::Unit::Second).unwrap_or(local);
        // The field of the format is in UTC, and cameras that know no offset write their own time there. The other tells
        // the offset, or that there is none.
        let utc = offset.unwrap_or(Offset::UTC).to_timestamp(local).map_or(local, |time| Offset::UTC.to_datetime(time));
        let utc = format!("creation_time={}Z", utc.strftime("%Y-%m-%dT%H:%M:%S"));
        let own = local.strftime("%Y-%m-%dT%H:%M:%S");
        let zone = offset.map(|offset| {
            let seconds = offset.seconds();
            let (hours, minutes) = (seconds.abs() / 3600, seconds.abs() / 60 % 60);
            format!("{}{hours:02}{minutes:02}", if seconds < 0 { '-' } else { '+' })
        });
        let own = format!("com.apple.quicktime.creationdate={own}{}", zone.unwrap_or_default());
        strings(&["-metadata", &utc, "-metadata", &own])
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Stream {
    Picture,
    Sound,
}

impl Stream {
    fn specifier(self) -> &'static str {
        match self {
            Self::Picture => "V:0",
            Self::Sound => "a:0",
        }
    }
}

/// A packet of a stream. Times are in microseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Packet {
    /// When it plays, and when it is decoded.
    shown: i64,
    decoded: i64,
    duration: i64,
    size: u64,
    is_key: bool,
    /// An edit list hides it.
    is_hidden: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    /// The time the file begins with, from which players and ffmpeg count.
    start: i64,
    pub packets: Vec<Packet>,
}

impl Listing {
    /// Parses `ffprobe -of compact`. `None` when a packet lacks its times.
    fn parse(text: &str) -> Option<Self> {
        let (mut rows, mut time_base, mut start) = (Vec::new(), None, 0);
        for line in text.lines() {
            let mut parts = line.split('|');
            let section = parts.next()?;
            let fields = parts.filter_map(|part| part.split_once('='));
            match section {
                "packet" => rows.push(fields.collect::<Vec<_>>()),
                "stream" => {
                    let base = fields.into_iter().find(|(key, _)| *key == "time_base")?.1;
                    let (numerator, denominator) = base.split_once('/')?;
                    time_base = Some((numerator.parse::<i128>().ok()?, denominator.parse::<i128>().ok()?));
                }
                "format" => {
                    let time = fields.into_iter().find(|(key, _)| *key == "start_time")?.1;
                    let time = time.parse().ok().and_then(|time| SignedDuration::try_from_secs_f64(time).ok());
                    start = time.map_or(Some(0), |time| i64::try_from(time.as_micros()).ok())?;
                }
                _ => {}
            }
        }
        let Some((numerator, denominator)) = time_base.filter(|(_, denominator)| *denominator > 0) else {
            return rows.is_empty().then(Self::default);
        };
        let packets = rows.into_iter().map(|row| {
            let field = |name| row.iter().find(|(key, _)| *key == name).map(|(_, value)| *value);
            let ticks = |name| field(name)?.parse::<i128>().ok();
            let time = |ticks: i128| i64::try_from((ticks * numerator * 1_000_000).div_euclid(denominator)).ok();
            Some(Packet {
                shown: time(ticks("pts")?)?,
                decoded: time(ticks("dts")?)?,
                duration: time(ticks("duration").unwrap_or(0))?,
                size: field("size")?.parse().ok()?,
                is_key: field("flags")?.contains('K'),
                is_hidden: field("flags")?.contains('D'),
            })
        });
        Some(Self { start, packets: packets.collect::<Option<_>>()? })
    }
}

/// What a copy holds.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    /// The start that was chosen and the key frame the copy begins with, from the beginning of the video.
    start: i64,
    key: i64,
    /// From when on, counted from the key frame, nothing is decoded any more; `None` for all up to the end.
    until: Option<i64>,
    /// When the last packet of the sound begins, counted from the key frame.
    last_sound: i64,
    /// The sizes of the packets, which nothing changes.
    picture: Vec<u64>,
    sound: Vec<u64>,
}

impl Part {
    fn of(picture: &Listing, sound: &Listing, cut: Cut) -> Option<Self> {
        let begin = picture.start;
        let [start, end] = [cut.start, cut.end].map(|time| i64::try_from(time.as_micros()).unwrap_or(i64::MAX));
        let frames = &picture.packets;
        let first = frames
            .iter()
            .position(|packet| packet.is_key && !packet.is_hidden && packet.shown - begin >= start - ROUNDING)?;
        let key = frames[first].shown;
        // Frames are stored in the order they are decoded, those that others are made from first. One that shows after the
        // end takes those before it that need it along.
        let count = frames[first..].iter().position(|packet| packet.shown - begin >= end - ROUNDING);
        let last = count.map_or(frames.len(), |count| first + count);
        // With an open group some frames after a key frame show before it and need frames that are not in the copy.
        let kept: Vec<&Packet> = frames[first..last].iter().filter(|packet| packet.shown >= key).collect();
        let shown_until = kept.iter().map(|packet| packet.shown + packet.duration).max()?;
        let heard: Vec<&Packet> = sound
            .packets
            .iter()
            // A packet of compressed sound holds some of the next one, too.
            .filter(|packet| packet.shown >= key && packet.shown + 2 * packet.duration <= shown_until)
            .collect();
        let delay = (key - begin - start).max(0);
        let length = end.min(shown_until - begin).max(start) - start;
        let is_lacking = delay > MAX_DELAY || (end - start - (shown_until - key)).max(0) > (end - start) / MAX_LOSS;
        // Where a hidden packet lies in the middle, times do not follow one another as they are stored.
        if length <= 0 || is_lacking || kept.iter().chain(&heard).any(|packet| packet.is_hidden) {
            return None;
        }
        Some(Self {
            start: start.min(key - begin),
            key: key - begin,
            until: (last < frames.len()).then(|| i64::midpoint(frames[last - 1].decoded, frames[last].decoded) - key),
            last_sound: heard.last().map_or(0, |packet| packet.shown - key),
            picture: kept.iter().map(|packet| packet.size).collect(),
            sound: heard.iter().map(|packet| packet.size).collect(),
        })
    }

    fn picture_filter(&self) -> String {
        let early = format!("lt(pts*tb\\,{})", seconds(-ROUNDING));
        match self.until {
            Some(until) => format!("noise=drop={early}+gte(dts*tb\\,{})", seconds(until)),
            None => format!("noise=drop={early}"),
        }
    }

    fn sound_filter(&self) -> String {
        let last = seconds(self.last_sound + ROUNDING);
        format!("noise=drop=lt(pts*tb\\,{})+gt(pts*tb\\,{last})", seconds(-ROUNDING))
    }

    /// Whether these are the packets of the copy and no others, with nothing before its beginning.
    fn is_all_in(&self, picture: &Listing, sound: &Listing) -> bool {
        let holds = |listing: &Listing, sizes: &[u64]| {
            listing.packets.iter().map(|packet| packet.size).eq(sizes.iter().copied())
        };
        let first = picture.packets.iter().map(|packet| packet.shown).min();
        holds(picture, &self.picture)
            && holds(sound, &self.sound)
            && picture.packets.first().is_some_and(|packet| packet.is_key && Some(packet.shown) == first)
    }
}

/// Microseconds as ffmpeg reads seconds.
fn seconds(micros: i64) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let micros = micros.unsigned_abs();
    format!("{sign}{}.{:06}", micros / 1_000_000, micros % 1_000_000)
}

fn micros(count: i64) -> Duration {
    Duration::from_micros(count.max(0).unsigned_abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames of a tenth of a second each, by when they show and whether they are key frames, stored in this order.
    fn frames(shown: &[(i64, bool)]) -> Listing {
        let packet = |(index, (shown, is_key)): (usize, &(i64, bool))| Packet {
            shown: shown * 100_000,
            decoded: (i64::try_from(index).expect("few") - 2) * 100_000,
            duration: 100_000,
            size: 1000 + shown.unsigned_abs(),
            is_key: *is_key,
            is_hidden: false,
        };
        Listing { start: 0, packets: shown.iter().enumerate().map(packet).collect() }
    }

    /// `count` frames without reordering, of which every `gap`th is a key frame.
    fn plain(count: i64, gap: i64) -> Listing {
        frames(&(0..count).map(|frame| (frame, frame % gap == 0)).collect::<Vec<_>>())
    }

    fn cut(start: u64, end: u64) -> Cut {
        Cut { start: Duration::from_millis(start), end: Duration::from_millis(end) }
    }

    fn kept(picture: &Listing, sound: &Listing, cut: Cut) -> Option<(i64, Vec<u64>, usize)> {
        let part = Part::of(picture, sound, cut)?;
        Some((part.key - part.start, part.picture.iter().map(|size| size - 1000).collect(), part.sound.len()))
    }

    #[test]
    fn a_copy_begins_at_the_next_key_frame_and_ends_with_what_was_chosen() {
        let none = Listing::default();
        let picture = plain(100, 5);
        assert_eq!(kept(&picture, &none, cut(1000, 5000)), Some((0, (10..50).collect(), 0)));
        assert_eq!(kept(&picture, &none, cut(1001, 5001)), Some((499_000, (15..51).collect(), 0)));
        let to_the_end = Part::of(&picture, &none, cut(5000, 10_000)).expect("a part");
        assert_eq!((to_the_end.until, to_the_end.picture.len()), (None, 50));
        assert_eq!(kept(&picture, &none, cut(9600, 10_000)), None, "no key frame is in it");
        assert_eq!(kept(&none, &none, cut(0, 1000)), None);
    }

    #[test]
    fn a_copy_that_lacks_too_much_is_none() {
        let none = Listing::default();
        assert_eq!(kept(&plain(100, 5), &none, cut(1100, 3100)), Some((400_000, (15..31).collect(), 0)), "a fifth");
        assert_eq!(kept(&plain(100, 5), &none, cut(1100, 3000)), None, "more than a fifth");
        assert!(kept(&plain(300, 12), &none, cut(100, 20_000)).is_some());
        assert_eq!(kept(&plain(300, 14), &none, cut(100, 20_000)), None, "the next key frame is far");
    }

    #[test]
    fn frames_that_others_beyond_the_end_are_made_from_go_with_them() {
        // Three frames between two others are made from both, which are stored first.
        let reordered: Vec<(i64, bool)> = [0]
            .into_iter()
            .chain((0..25).flat_map(|n| [4, 2, 1, 3].map(|m| n * 4 + m)))
            .map(|f| (f, f % 20 == 0))
            .collect();
        let picture = frames(&reordered);
        let none = Listing::default();
        let part = Part::of(&picture, &none, cut(2000, 6200)).expect("a part");
        // The key frame at 20 is stored before 18, 17 and 19, which show before it.
        assert_eq!(part.picture.iter().map(|size| size - 1000).max(), Some(60), "61 needs 64");
        assert_eq!(part.picture.iter().map(|size| size - 1000).min(), Some(20));
        assert_eq!(part.picture.len(), 41);
        let on_the_edge = Part::of(&picture, &none, cut(2000, 6000)).expect("a part");
        assert_eq!(on_the_edge.picture.iter().map(|size| size - 1000).max(), Some(56));
    }

    #[test]
    fn sound_stays_within_the_picture_with_what_it_says_of_the_next() {
        let picture = plain(100, 5);
        let part = Part::of(&picture, &plain(200, 1), cut(1000, 5000)).expect("a part");
        assert_eq!((part.sound.first(), part.sound.last()), (Some(&1010), Some(&1048)));
        assert_eq!(part.last_sound, 3_800_000);
        let silent = Part::of(&picture, &plain(5, 1), cut(1000, 5000)).expect("a part");
        assert!(silent.sound.is_empty(), "the sound ended before");
    }

    #[test]
    fn hidden_packets_are_no_part_of_a_copy() {
        let none = Listing::default();
        let mut picture = plain(100, 5);
        picture.packets[10].is_hidden = true;
        assert_eq!(kept(&picture, &none, cut(1000, 5000)), Some((500_000, (15..50).collect(), 0)));
        picture.packets[20].is_hidden = true;
        assert_eq!(kept(&picture, &none, cut(1000, 5000)), None, "one lies in the middle");
    }

    #[test]
    fn times_count_from_where_the_file_begins() {
        let mut picture = plain(100, 5);
        picture.start = 1_400_000;
        for packet in &mut picture.packets {
            packet.shown += 1_400_000;
            packet.decoded += 1_400_000;
        }
        let part = Part::of(&picture, &Listing::default(), cut(1000, 5000)).expect("a part");
        assert_eq!((part.key, part.picture.len()), (1_000_000, 40));
    }

    #[test]
    fn anything_but_the_part_is_noticed() {
        let (picture, sound) = (plain(100, 5), plain(100, 1));
        let part = Part::of(&picture, &sound, cut(1000, 5000)).expect("a part");
        let copy = |listing: &Listing, from: usize, to: usize| Listing {
            start: 0,
            packets: listing.packets[from..to].to_vec(),
        };
        let heard = copy(&sound, 10, 49);
        assert!(part.is_all_in(&copy(&picture, 10, 50), &heard));
        assert!(!part.is_all_in(&copy(&picture, 9, 50), &heard), "a frame before");
        assert!(!part.is_all_in(&copy(&picture, 10, 51), &heard), "a frame after");
        assert!(!part.is_all_in(&copy(&picture, 10, 49), &heard), "a frame is missing");
        assert!(!part.is_all_in(&copy(&picture, 10, 50), &copy(&sound, 9, 49)), "sound from before");
        assert!(!part.is_all_in(&copy(&picture, 10, 50), &copy(&sound, 10, 50)), "sound from after");
        let mut early = copy(&picture, 10, 50);
        early.packets[3].shown = 0;
        assert!(!part.is_all_in(&early, &heard), "a frame shows before the first");
    }

    #[test]
    fn packets_are_read_as_ffprobe_lists_them() {
        let text = "packet|pts=-1024|dts=-1024|duration=1024|size=6|flags=KD_\n\
                    packet|pts=0|dts=0|duration=N/A|size=371|flags=K__\n\
                    stream|time_base=1/48000\nformat|start_time=-0.021333\n";
        let packet = |shown, duration, size, is_hidden| Packet {
            shown,
            decoded: shown,
            duration,
            size,
            is_key: true,
            is_hidden,
        };
        let packets = vec![packet(-21_334, 21_333, 6, true), packet(0, 0, 371, false)];
        assert_eq!(Listing::parse(text), Some(Listing { start: -21_333, packets }));
        let none = Listing::default();
        assert_eq!(Listing::parse("format|start_time=0.000000\n"), Some(none.clone()), "there is no such stream");
        assert_eq!(Listing::parse("stream|time_base=1/90000\nformat|start_time=N/A\n"), Some(none));
        let unknown =
            "packet|pts=N/A|dts=0|duration=1|size=1|flags=K__\nstream|time_base=1/25\nformat|start_time=0.0\n";
        assert_eq!(Listing::parse(unknown), None);
        assert_eq!(Listing::parse("packet|pts=0|dts=0|size=1|flags=K__\nformat|start_time=0.0\n"), None);
    }

    #[test]
    fn the_time_of_a_recording_is_told_as_phones_do() {
        let local = jiff::civil::date(2024, 1, 24).at(0, 50, 14, 400_000_000);
        let options = |offset| {
            let options = Recorded { local, offset }.options();
            options.into_iter().filter(|option| option != "-metadata").collect::<Vec<_>>()
        };
        assert_eq!(
            options(Offset::from_seconds(3600).ok()),
            ["creation_time=2024-01-23T23:50:14Z", "com.apple.quicktime.creationdate=2024-01-24T00:50:14+0100"]
        );
        assert_eq!(
            options(Offset::from_seconds(-12_600).ok()),
            ["creation_time=2024-01-24T04:20:14Z", "com.apple.quicktime.creationdate=2024-01-24T00:50:14-0330"]
        );
        assert_eq!(
            options(None),
            ["creation_time=2024-01-24T00:50:14Z", "com.apple.quicktime.creationdate=2024-01-24T00:50:14"]
        );
    }
}
