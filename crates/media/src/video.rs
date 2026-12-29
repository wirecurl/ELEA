//! Video facts from ffprobe, and what ffmpeg needs to make posters and transcodes.

use std::time::Duration;

use serde::Deserialize;

use crate::error::{Error, Tool};

/// Reads nothing but the one file, as MP4 or its relatives and with the codecs phones and cameras record in.
pub(crate) const STRANGERS_INPUT: &[&str] = &[
    "-protocol_whitelist",
    "file",
    "-f",
    "mov",
    "-codec_whitelist",
    "h264,hevc,av1,libdav1d,vp9,mpeg4,h263,mjpeg,aac,mp3,mp3float,amrnb,amrwb,alac,opus,pcm_s16le,pcm_s16be",
    "-threads",
    "1",
];

/// What ffprobe reports about a video.
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    pub duration: Option<Duration>,
    /// Width as displayed, with the rotation applied.
    pub width: u32,
    /// Height as displayed, with the rotation applied.
    pub height: u32,
    /// Clockwise rotation for display in degrees: 0, 90, 180 or 270.
    pub rotation: u16,
    pub video_codec: VideoCodec,
    /// Whether its pixels are 8 bits deep with 4:2:0 chroma, the only ones every decoder of H.264 takes.
    pub common_pixels: bool,
    pub audio_codec: Option<AudioCodec>,
    pub frame_rate: Option<f64>,
    pub container: Container,
    pub hdr: Option<Hdr>,
    /// The size of the file or clip in bytes.
    pub size: Option<u64>,
    /// Whether an MP4 has its index behind the media data, so that a player reads its end before it begins.
    pub index_last: bool,
}

/// Above this many bits a second a video is not light. A connection of 20 Mbit/s then still brings it 1.6 times as fast
/// as it plays, and from here down a light version would hardly be smaller.
const LIGHT_BIT_RATE: u64 = 12_000_000;
/// A smaller file is there about as soon as its end would be, so where its index lies does not matter.
const SMALL: u64 = 4 << 20;

impl Probe {
    /// Whether every client plays the video as it is, and at once over a common connection. Any other gets a light
    /// version from [`Media::transcode`](crate::Media::transcode).
    #[must_use]
    pub fn is_light(&self) -> bool {
        self.has_light_picture()
            && self.container == Container::Mp4
            && matches!(self.audio_codec, None | Some(AudioCodec::Aac))
            && !(self.index_last && self.size.is_none_or(|size| size > SMALL))
    }

    /// Whether a light version may keep the picture as it is, as far as this tells: its key frames may lie far apart.
    #[must_use]
    pub fn has_light_picture(&self) -> bool {
        self.video_codec == VideoCodec::H264
            && self.common_pixels
            && self.hdr.is_none()
            && self.bit_rate().is_some_and(|rate| rate <= LIGHT_BIT_RATE)
    }

    /// Bits a second on average, sound included.
    fn bit_rate(&self) -> Option<u64> {
        let millis = u64::try_from(self.duration?.as_millis()).ok()?;
        self.size?.saturating_mul(8000).checked_div(millis)
    }
}

/// Key frames of a light version lie this many seconds apart at most, since a player that seeks decodes from the last.
pub(crate) const KEY_FRAME_SECONDS: u32 = 2;
/// Frames a second beyond what common decoders and screens show, as of slow motion.
pub(crate) const MAX_FRAME_RATE: f64 = 60.0;

/// The most bits a second of the picture of a light version of this size.
pub(crate) fn light_bit_rate(width: u32, height: u32) -> u32 {
    match u64::from(width) * u64::from(height) {
        0..500_000 => 2_500_000,
        500_000..1_300_000 => 5_000_000,
        _ => 8_000_000,
    }
}

/// Whether the key frames of a stream are close enough to seek in, from its packets as ffprobe lists them, each with its
/// time and flags.
pub(crate) fn key_frames_are_close(packets: &str) -> bool {
    let mut last_key = 0.0;
    let mut end = 0.0;
    for packet in packets.lines() {
        let mut fields = packet.split(',');
        let Some(time) = fields.next().and_then(|time| time.parse::<f64>().ok()) else { return false };
        end = f64::max(end, time);
        if fields.next().is_some_and(|flags| flags.starts_with('K')) {
            if time - last_key > KEPT_KEY_FRAME_SECONDS {
                return false;
            }
            last_key = time;
        }
    }
    end > 0.0 && end - last_key <= KEPT_KEY_FRAME_SECONDS
}

/// Key frames of a picture that is kept may lie a little further apart than those made here.
const KEPT_KEY_FRAME_SECONDS: f64 = 3.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoCodec {
    H264,
    Hevc,
    Vp9,
    Av1,
    /// Any other codec, by ffmpeg's name for it.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioCodec {
    Aac,
    Mp3,
    Opus,
    /// Any other codec, by ffmpeg's name for it.
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Container {
    /// MP4, `QuickTime` and their relatives (3GP, M4V).
    Mp4,
    /// Any other container, by ffmpeg's name for it.
    Other(String),
}

/// The transfer function of an HDR video, which posters and transcodes tone-map to SDR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hdr {
    /// Perceptual quantizer (SMPTE ST 2084), as in HDR10 and Dolby Vision.
    Pq,
    /// Hybrid log-gamma, as iPhones record.
    Hlg,
}

/// The codecs a client decodes. Every client plays MP4, so the container is not part of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Playback {
    pub video: Vec<VideoCodec>,
    pub audio: Vec<AudioCodec>,
}

/// Whether a client with `playback` needs a transcode to play the video, rather than the
/// original: it does unless the container is MP4 and it decodes both codecs.
#[must_use]
pub fn needs_transcode(probe: &Probe, playback: &Playback) -> bool {
    probe.container != Container::Mp4
        || !playback.video.contains(&probe.video_codec)
        || probe.audio_codec.as_ref().is_some_and(|codec| !playback.audio.contains(codec))
}

/// The largest transcode is 1080p in either orientation.
const MAX_LONG_EDGE: u64 = 1920;
const MAX_SHORT_EDGE: u64 = 1080;

/// The transcode's size: the displayed size scaled down to fit 1920 x 1080 (or 1080 x 1920), in
/// even numbers as H.264 with 4:2:0 chroma needs.
pub(crate) fn transcode_size(width: u32, height: u32) -> (u32, u32) {
    let (width, height) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (long, short) = (width.max(height), width.min(height));
    // The scale factor is the smallest of 1, 1920 / long and 1080 / short, kept as a fraction.
    let (mut numerator, mut denominator) = (1, 1);
    for (limit, edge) in [(MAX_LONG_EDGE, long), (MAX_SHORT_EDGE, short)] {
        if limit * denominator < numerator * edge {
            (numerator, denominator) = (limit, edge);
        }
    }
    let even = |edge: u64| u32::try_from((edge * numerator / denominator).max(2) & !1).unwrap_or(u32::MAX - 1);
    (even(width), even(height))
}

/// The filter that tone-maps HDR to SDR with BT.709 primaries; `full_range` for JPEG posters.
pub(crate) fn tone_map(hdr: Hdr, full_range: bool) -> String {
    let transfer = match hdr {
        Hdr::Pq => "smpte2084",
        Hdr::Hlg => "arib-std-b67",
    };
    let (range, format) = if full_range { ("full", "yuvj420p") } else { ("tv", "yuv420p") };
    format!(
        "zscale=tin={transfer}:pin=bt2020:min=bt2020nc:t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,\
         tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r={range},format={format}"
    )
}

#[derive(Deserialize)]
struct Output {
    #[serde(default)]
    streams: Vec<Stream>,
    format: Option<Format>,
}

#[derive(Deserialize)]
struct Stream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    color_transfer: Option<String>,
    pix_fmt: Option<String>,
    #[serde(default)]
    side_data_list: Vec<SideData>,
    tags: Option<StreamTags>,
    disposition: Option<Disposition>,
}

#[derive(Deserialize)]
struct SideData {
    rotation: Option<f64>,
}

#[derive(Deserialize)]
struct StreamTags {
    rotate: Option<String>,
}

#[derive(Deserialize)]
struct Disposition {
    #[serde(default)]
    attached_pic: u8,
}

#[derive(Deserialize)]
struct Format {
    #[serde(rename = "format_name")]
    name: Option<String>,
    duration: Option<String>,
    size: Option<String>,
}

/// Parses `ffprobe -print_format json -show_format -show_streams`. Where the index lies is not in it.
pub(crate) fn parse_probe(json: &[u8]) -> Result<Probe, Error> {
    let output: Output = serde_json::from_slice(json)
        .map_err(|error| Error::Output { tool: Tool::Ffprobe, message: error.to_string() })?;
    let is_video = |stream: &&Stream| {
        stream.codec_type.as_deref() == Some("video")
            && stream.disposition.as_ref().is_none_or(|disposition| disposition.attached_pic == 0)
    };
    let video = output.streams.iter().find(is_video).ok_or(Error::NoVideoStream)?;
    let audio = output.streams.iter().find(|stream| stream.codec_type.as_deref() == Some("audio"));
    let (Some(stored_width), Some(stored_height)) = (video.width, video.height) else {
        return Err(Error::Output { tool: Tool::Ffprobe, message: "the video stream has no size".into() });
    };
    let rotation = rotation(video);
    let (width, height) =
        if rotation % 180 == 90 { (stored_height, stored_width) } else { (stored_width, stored_height) };
    let format = output.format.as_ref();
    Ok(Probe {
        duration: format
            .and_then(|format| format.duration.as_deref()?.parse().ok())
            .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok()),
        width,
        height,
        rotation,
        video_codec: match video.codec_name.as_deref().unwrap_or_default() {
            "h264" => VideoCodec::H264,
            "hevc" => VideoCodec::Hevc,
            "vp9" => VideoCodec::Vp9,
            "av1" => VideoCodec::Av1,
            other => VideoCodec::Other(other.to_owned()),
        },
        common_pixels: matches!(video.pix_fmt.as_deref(), Some("yuv420p" | "yuvj420p")),
        audio_codec: audio.map(|audio| match audio.codec_name.as_deref().unwrap_or_default() {
            "aac" => AudioCodec::Aac,
            "mp3" => AudioCodec::Mp3,
            "opus" => AudioCodec::Opus,
            other => AudioCodec::Other(other.to_owned()),
        }),
        frame_rate: [&video.avg_frame_rate, &video.r_frame_rate]
            .into_iter()
            .find_map(|rate| frame_rate(rate.as_deref()?)),
        container: match format.and_then(|format| format.name.as_deref()) {
            Some(name) if name.split(',').any(|part| part == "mp4" || part == "mov") => Container::Mp4,
            name => Container::Other(name.unwrap_or_default().to_owned()),
        },
        hdr: match video.color_transfer.as_deref() {
            Some("smpte2084") => Some(Hdr::Pq),
            Some("arib-std-b67") => Some(Hdr::Hlg),
            _ => None,
        },
        size: format.and_then(|format| format.size.as_deref()?.parse().ok()),
        index_last: false,
    })
}

/// The clockwise display rotation. ffmpeg 5 and later report the display matrix, whose angle is
/// counter-clockwise; older versions a `rotate` tag that is clockwise.
fn rotation(stream: &Stream) -> u16 {
    let matrix = stream.side_data_list.iter().find_map(|side_data| side_data.rotation).map(|degrees| -degrees);
    let tag = || stream.tags.as_ref()?.rotate.as_deref()?.trim().parse::<f64>().ok();
    let degrees = matrix.or_else(tag).unwrap_or(0.0).rem_euclid(360.0);
    match degrees {
        45.0..135.0 => 90,
        135.0..225.0 => 180,
        225.0..315.0 => 270,
        _ => 0,
    }
}

fn frame_rate(text: &str) -> Option<f64> {
    let (numerator, denominator) = text.split_once('/')?;
    let rate = numerator.parse::<f64>().ok()? / denominator.parse::<f64>().ok()?;
    (rate.is_finite() && rate > 0.0).then_some(rate)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn probe(value: &serde_json::Value) -> Result<Probe, Error> {
        parse_probe(value.to_string().as_bytes())
    }

    fn iphone(side_data: &serde_json::Value) -> serde_json::Value {
        json!({
            "streams": [
                {"codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 1080,
                 "avg_frame_rate": "30000/1001", "r_frame_rate": "30/1", "color_transfer": "arib-std-b67",
                 "pix_fmt": "yuv420p10le",
                 "side_data_list": side_data, "disposition": {"attached_pic": 0}},
                {"codec_type": "audio", "codec_name": "aac"},
                {"codec_type": "data", "codec_name": "none"}
            ],
            "format": {"format_name": "mov,mp4,m4a,3gp,3g2,mj2", "duration": "3.033000", "size": "21000000"}
        })
    }

    #[test]
    fn reads_a_rotated_hdr_iphone_video() {
        let probe =
            probe(&iphone(&json!([{"side_data_type": "Display Matrix", "rotation": -90}]))).expect("a valid probe");
        assert_eq!((probe.width, probe.height, probe.rotation), (1080, 1920, 90));
        assert_eq!(probe.video_codec, VideoCodec::Hevc);
        assert_eq!(probe.audio_codec, Some(AudioCodec::Aac));
        assert_eq!(probe.container, Container::Mp4);
        assert_eq!(probe.hdr, Some(Hdr::Hlg));
        assert_eq!(probe.duration, Some(Duration::from_millis(3033)));
        assert!(probe.frame_rate.is_some_and(|rate| (rate - 29.97).abs() < 0.01));
        assert_eq!((probe.common_pixels, probe.size), (false, Some(21_000_000)));
    }

    #[test]
    fn rotation_comes_from_the_matrix_or_the_old_tag() {
        for (matrix, expected) in [(90.0, 270), (-90.0, 90), (180.0, 180), (-180.0, 180), (0.0, 0), (-89.9, 90)] {
            let value = iphone(&json!([{"rotation": matrix}]));
            assert_eq!(probe(&value).map(|probe| probe.rotation).ok(), Some(expected), "{matrix}");
        }
        let mut value = iphone(&json!([]));
        value["streams"][0]["tags"] = json!({"rotate": "90"});
        assert_eq!(probe(&value).map(|probe| (probe.rotation, probe.width)).ok(), Some((90, 1080)));
    }

    #[test]
    fn cover_art_is_not_the_video_and_odd_values_are_dropped() {
        let value = json!({
            "streams": [
                {"codec_type": "video", "codec_name": "mjpeg", "width": 300, "height": 300, "disposition": {"attached_pic": 1}},
                {"codec_type": "video", "codec_name": "mpeg4", "width": 640, "height": 480, "avg_frame_rate": "0/0", "r_frame_rate": "25/1"}
            ],
            "format": {"format_name": "avi", "duration": "N/A"}
        });
        let probe = probe(&value).expect("a valid probe");
        assert_eq!(probe.video_codec, VideoCodec::Other("mpeg4".into()));
        assert_eq!((probe.width, probe.audio_codec.clone(), probe.duration, probe.hdr), (640, None, None, None));
        assert_eq!(probe.frame_rate, Some(25.0));
        assert_eq!(probe.container, Container::Other("avi".into()));
    }

    #[test]
    fn files_without_video_or_size_fail_with_typed_errors() {
        let audio_only = json!({"streams": [{"codec_type": "audio", "codec_name": "mp3"}], "format": {}});
        assert!(matches!(probe(&audio_only), Err(Error::NoVideoStream)));
        assert!(matches!(probe(&json!({})), Err(Error::NoVideoStream)));
        let sizeless = json!({"streams": [{"codec_type": "video", "codec_name": "h264"}]});
        assert!(matches!(probe(&sizeless), Err(Error::Output { .. })));
        assert!(matches!(parse_probe(b"not json"), Err(Error::Output { .. })));
    }

    #[test]
    fn transcodes_fit_1080p_in_even_sizes() {
        assert_eq!(transcode_size(3840, 2160), (1920, 1080));
        assert_eq!(transcode_size(2160, 3840), (1080, 1920));
        assert_eq!(transcode_size(1920, 1080), (1920, 1080));
        assert_eq!(transcode_size(1280, 720), (1280, 720));
        assert_eq!(transcode_size(1440, 1080), (1440, 1080));
        assert_eq!(transcode_size(4000, 3000), (1440, 1080), "4:3 is limited by its short edge");
        assert_eq!(transcode_size(5000, 1000), (1920, 384), "a panorama by its long edge");
        assert_eq!(transcode_size(641, 361), (640, 360));
        assert_eq!(transcode_size(1, 1), (2, 2));
        assert_eq!(transcode_size(0, 0), (2, 2));
    }

    fn sample(video: VideoCodec, audio: Option<AudioCodec>, container: Container) -> Probe {
        Probe {
            duration: None,
            width: 1920,
            height: 1080,
            rotation: 0,
            video_codec: video,
            common_pixels: true,
            audio_codec: audio,
            frame_rate: None,
            container,
            hdr: None,
            size: None,
            index_last: false,
        }
    }

    /// Ten seconds of H.264 and AAC in MP4 at `rate` bits a second.
    fn light(rate: u64) -> Probe {
        Probe {
            duration: Some(Duration::from_secs(10)),
            size: Some(rate * 10 / 8),
            ..sample(VideoCodec::H264, Some(AudioCodec::Aac), Container::Mp4)
        }
    }

    #[test]
    fn light_is_what_every_client_plays_at_once() {
        let phone = light(8_000_000);
        assert!(phone.is_light() && light(12_000_000).is_light());
        assert!(Probe { audio_codec: None, ..phone.clone() }.is_light(), "silent");
        for (heavy, why) in [
            (light(12_000_100), "more bits than a common connection brings"),
            (Probe { index_last: true, ..phone.clone() }, "a player reads its end first"),
            (Probe { video_codec: VideoCodec::Hevc, ..phone.clone() }, "HEVC"),
            (Probe { common_pixels: false, ..phone.clone() }, "10 bits or 4:2:2"),
            (Probe { hdr: Some(Hdr::Hlg), ..phone.clone() }, "HDR"),
            (Probe { audio_codec: Some(AudioCodec::Other("pcm_s16le".into())), ..phone.clone() }, "PCM"),
            (Probe { audio_codec: Some(AudioCodec::Mp3), ..phone.clone() }, "MP3"),
            (Probe { container: Container::Other("avi".into()), ..phone.clone() }, "AVI"),
            (Probe { duration: None, ..phone.clone() }, "without a length nobody knows its rate"),
            (Probe { duration: Some(Duration::ZERO), ..phone.clone() }, "nor without any"),
            (Probe { size: None, ..phone.clone() }, "nor without its size"),
        ] {
            assert!(!heavy.is_light(), "{why}");
        }
        let small = Probe { index_last: true, size: Some(4 << 20), ..phone };
        assert!(small.is_light(), "small enough that its index may come last");
    }

    #[test]
    fn a_light_version_may_keep_a_light_picture() {
        let tail = Probe { index_last: true, ..light(8_000_000) };
        assert!(tail.has_light_picture() && !tail.is_light());
        assert!(!light(20_000_000).has_light_picture());
    }

    #[test]
    fn key_frames_are_close_when_no_gap_is_long() {
        assert!(key_frames_are_close("0.000000,K__\n0.066667,___\n0.033333,___\n2.000000,K__\n4.900000,___\n"));
        assert!(!key_frames_are_close("0.000000,K__\n2.000000,___\n4.000000,___\n8.000000,K__\n"), "between two");
        assert!(!key_frames_are_close("0.000000,K__\n2.000000,___\n4.000000,___\n"), "after the last");
        assert!(!key_frames_are_close("N/A,K__\n"));
        assert!(!key_frames_are_close(""));
    }

    #[test]
    fn small_pictures_get_fewer_bits() {
        let rates = [(1920, 1080), (1080, 1920), (1440, 1080), (1280, 720), (960, 720), (640, 480)]
            .map(|(width, height)| light_bit_rate(width, height));
        assert_eq!(rates, [8_000_000, 8_000_000, 8_000_000, 5_000_000, 5_000_000, 2_500_000]);
    }

    #[test]
    fn a_transcode_is_needed_only_for_what_the_client_cannot_play() {
        let browser =
            Playback { video: vec![VideoCodec::H264, VideoCodec::Vp9], audio: vec![AudioCodec::Aac, AudioCodec::Opus] };
        let iphone = Playback { video: vec![VideoCodec::H264, VideoCodec::Hevc], audio: vec![AudioCodec::Aac] };
        let hevc = sample(VideoCodec::Hevc, Some(AudioCodec::Aac), Container::Mp4);
        assert!(needs_transcode(&hevc, &browser));
        assert!(!needs_transcode(&hevc, &iphone));
        let silent = sample(VideoCodec::H264, None, Container::Mp4);
        assert!(!needs_transcode(&silent, &browser));
        let pcm = sample(VideoCodec::H264, Some(AudioCodec::Other("pcm_s16le".into())), Container::Mp4);
        assert!(needs_transcode(&pcm, &iphone));
        let avchd = sample(VideoCodec::H264, Some(AudioCodec::Aac), Container::Other("mpegts".into()));
        assert!(needs_transcode(&avchd, &browser));
        assert!(needs_transcode(&silent, &Playback::default()));
    }

    #[test]
    fn tone_mapping_names_the_input_transfer() {
        assert!(tone_map(Hdr::Hlg, true).starts_with("zscale=tin=arib-std-b67:"));
        assert!(tone_map(Hdr::Hlg, true).ends_with("r=full,format=yuvj420p"));
        assert!(tone_map(Hdr::Pq, false).starts_with("zscale=tin=smpte2084:"));
        assert!(tone_map(Hdr::Pq, false).ends_with("r=tv,format=yuv420p"));
    }
}
