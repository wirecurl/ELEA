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
    pub audio_codec: Option<AudioCodec>,
    pub frame_rate: Option<f64>,
    pub container: Container,
    pub hdr: Option<Hdr>,
}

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
    format_name: Option<String>,
    duration: Option<String>,
}

/// Parses `ffprobe -print_format json -show_format -show_streams`.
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
        audio_codec: audio.map(|audio| match audio.codec_name.as_deref().unwrap_or_default() {
            "aac" => AudioCodec::Aac,
            "mp3" => AudioCodec::Mp3,
            "opus" => AudioCodec::Opus,
            other => AudioCodec::Other(other.to_owned()),
        }),
        frame_rate: [&video.avg_frame_rate, &video.r_frame_rate]
            .into_iter()
            .find_map(|rate| frame_rate(rate.as_deref()?)),
        container: match format.and_then(|format| format.format_name.as_deref()) {
            Some(name) if name.split(',').any(|part| part == "mp4" || part == "mov") => Container::Mp4,
            name => Container::Other(name.unwrap_or_default().to_owned()),
        },
        hdr: match video.color_transfer.as_deref() {
            Some("smpte2084") => Some(Hdr::Pq),
            Some("arib-std-b67") => Some(Hdr::Hlg),
            _ => None,
        },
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
                 "side_data_list": side_data, "disposition": {"attached_pic": 0}},
                {"codec_type": "audio", "codec_name": "aac"},
                {"codec_type": "data", "codec_name": "none"}
            ],
            "format": {"format_name": "mov,mp4,m4a,3gp,3g2,mj2", "duration": "3.033000"}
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
            audio_codec: audio,
            frame_rate: None,
            container,
            hdr: None,
        }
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
