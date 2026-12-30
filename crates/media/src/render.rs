//! Thumbnails, previews, hashes, video posters and transcodes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value};

use crate::Media;
use crate::confine::{Reach, Share};
use crate::error::{Error, Tool};
use crate::files::{ffmpeg_file, ffmpeg_input, persist, private, regular_file, vips_input};
use crate::metadata::{Metadata, Parsed, Tags};
use crate::motion::Clip;
use crate::netpbm::{self, Pixels};
use crate::phash::{self, PerceptualHash};
use crate::process::Run;
use crate::trim::Cut;
use crate::video::{
    KEY_FRAME_SECONDS, MAX_FRAME_RATE, Probe, key_frames_are_close, light_bit_rate, tone_map, transcode_size,
};

pub(crate) const VIPS_TIMEOUT: Duration = Duration::from_secs(120);
/// A full RAW decode through `ImageMagick` takes seconds even on fast machines.
const RAW_DECODE_TIMEOUT: Duration = Duration::from_secs(600);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(60);
const POSTER_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) struct Size {
    pub edge: u32,
    pub quality: u8,
}

pub(crate) const PREVIEW: Size = Size { edge: 2048, quality: 85 };
const THUMBNAIL: Size = Size { edge: 512, quality: 80 };
/// thumbhash takes at most 100 x 100 pixels.
const THUMBHASH_EDGE: u32 = 100;
/// The poster frame of a video in its work directory.
const POSTER: &str = "poster.jpg";

/// Embedded JPEGs in RAW files, as exiftool names them.
const EMBEDDED_JPEGS: &[&str] = &["JpgFromRaw", "PreviewImage", "OtherImage"];

/// Where the derived images go. The directories must exist, on the file system of [`Workplaces::drafts`]; each file is
/// made there and renamed into place when complete.
///
/// [`Workplaces::drafts`]: crate::Workplaces::drafts
#[derive(Debug, Clone, Copy)]
pub struct Renditions<'a> {
    /// A JPEG that fits 512 x 512 pixels.
    pub thumbnail: &'a Path,
    /// A JPEG that fits 2048 x 2048 pixels.
    pub preview: &'a Path,
}

/// The hashes computed from the rendered pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub thumbhash: Vec<u8>,
    pub perceptual_hash: PerceptualHash,
}

impl Media {
    /// Renders an image's thumbnail and preview, oriented and in sRGB, and hashes it.
    ///
    /// A RAW file is rendered from its largest embedded JPEG when that is at least as large as
    /// the preview (or the RAW itself): the camera rendered it from the same exposure, and it
    /// takes a fraction of the time and memory of a full decode. Otherwise the RAW is decoded.
    pub async fn render_image(
        &self,
        source: &Path,
        metadata: &Metadata,
        out: Renditions<'_>,
    ) -> Result<Rendered, Error> {
        let source = regular_file(source).await?;
        if !metadata.parsed.camera_raw {
            return self.render_from(&source, out).await;
        }
        if self.runner.strangers {
            return Err(Error::Unsupported { mime_type: metadata.parsed.mime_type.clone() });
        }
        let work = self.work_dir()?;
        let input = self.raw_input(&source, metadata, work.path()).await?;
        self.render_from(&input, out).await
    }

    /// Renders an image's preview alone, as [`render_image`](Self::render_image) does.
    pub async fn render_preview(&self, source: &Path, metadata: &Metadata, preview: &Path) -> Result<(), Error> {
        let source = regular_file(source).await?;
        let work = self.work_dir()?;
        let input =
            if metadata.parsed.camera_raw { self.raw_input(&source, metadata, work.path()).await? } else { source };
        let output = work.path().join("preview.jpg");
        self.thumbnail(&input, &output, &PREVIEW, work.path()).await?;
        persist(&output, preview, private()).await
    }

    /// Renders a video's poster frame as thumbnail and preview, and hashes it.
    pub async fn render_video(&self, source: &Path, probe: &Probe, out: Renditions<'_>) -> Result<Rendered, Error> {
        let source = regular_file(source).await?;
        let work = self.work_dir()?;
        let poster = work.path().join(POSTER);
        // A second in, past fades from black, but within very short clips.
        let seek = probe.duration.map_or(0.0, |duration| (duration.as_secs_f64() / 2.0).min(1.0));
        match self.poster(&source, probe, work.path(), seek).await {
            Err(Error::Failed { .. }) if seek > 0.0 => self.poster(&source, probe, work.path(), 0.0).await?,
            result => result?,
        }
        if tokio::fs::metadata(&poster).await.map_or(0, |file| file.len()) == 0 {
            return Err(Error::Output { tool: Tool::Ffmpeg, message: "no frame was decoded".into() });
        }
        self.render_from(&poster, out).await
    }

    /// Makes the light version of a video, or of the clip inside a motion photo, for every client and a common
    /// connection: H.264 and AAC in MP4 with the index in front, at most 1080p, tone-mapped to SDR, with a bounded bit
    /// rate and without what the metadata of the original tells. A picture that is light already is kept as it is.
    pub async fn transcode(
        &self,
        source: &Path,
        clip: Option<Clip>,
        probe: &Probe,
        destination: &Path,
    ) -> Result<(), Error> {
        let source = regular_file(source).await?;
        let input = ffmpeg_input(&source, clip);
        let keeps_picture = probe.has_light_picture()
            && self.key_frames_are_close(&source, input.clone(), encoding_time(probe.duration)).await?;
        self.make_light(&source, input, probe, None, keeps_picture, destination).await
    }

    /// Makes a light version, as [`transcode`](Self::transcode) does, of the part `cut` of a video alone, to the frame.
    /// Nothing of the rest is in it: the frames before and after never reach the encoder.
    pub async fn trim(&self, source: &Path, probe: &Probe, cut: Cut, destination: &Path) -> Result<(), Error> {
        let source = regular_file(source).await?;
        self.make_light(&source, ffmpeg_file(&source), probe, Some(cut), false, destination).await
    }

    pub(crate) async fn make_light(
        &self,
        source: &Path,
        input: OsString,
        probe: &Probe,
        cut: Option<Cut>,
        keeps_picture: bool,
        destination: &Path,
    ) -> Result<(), Error> {
        let work = self.work_dir()?;
        let output = work.path().join("transcode.mp4");
        let threads = self.limits.threads_awaited.to_string();
        let mut args = strings(&["-nostdin", "-hide_banner", "-loglevel", "error", "-filter_threads", &threads]);
        args.extend(strings(&["-threads", &threads]));
        if let Some(cut) = cut {
            args.extend(strings(&["-ss", &format!("{:.3}", cut.start.as_secs_f64())]));
        }
        args.push("-i".into());
        args.push(input);
        if let Some(cut) = cut {
            args.extend(strings(&["-t", &format!("{:.3}", cut.length().as_secs_f64())]));
        }
        args.extend(strings(&["-map", "0:V:0", "-map", "0:a:0?", "-map_metadata", "-1", "-map_chapters", "-1"]));
        if keeps_picture {
            args.extend(strings(&["-c:v", "copy"]));
        } else {
            args.extend(encoding(probe));
        }
        args.extend(strings(&["-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", "-threads", &threads]));
        args.extend(strings(&["-y", "-f", "mp4"]));
        args.push(ffmpeg_file(&output));
        // The processors go to whatever else wants them first.
        let run = Run {
            tool: Tool::Ffmpeg,
            program: &self.tools.ffmpeg,
            reach: Reach { read: &[source], work: Some(work.path()) },
            args: &args,
            envs: &[],
            share: Share { nice: 19, ..Share::default() },
            timeout: encoding_time(cut.map_or(probe.duration, |cut| Some(cut.length()))),
        };
        self.runner.run(run).await?;
        persist(&output, destination, private()).await
    }

    async fn key_frames_are_close(&self, source: &Path, input: OsString, timeout: Duration) -> Result<bool, Error> {
        let mut args = strings(&["-v", "error", "-select_streams", "V:0", "-show_entries", "packet=pts_time,flags"]);
        args.extend(strings(&["-of", "csv=p=0"]));
        args.push(input);
        let run = Run {
            tool: Tool::Ffprobe,
            program: &self.tools.ffprobe,
            reach: Reach { read: &[source], work: None },
            args: &args,
            envs: &[],
            share: Share::default(),
            timeout,
        };
        let packets = self.runner.run(run).await?;
        Ok(key_frames_are_close(&String::from_utf8_lossy(&packets)))
    }

    pub(crate) async fn render_from(&self, input: &Path, out: Renditions<'_>) -> Result<Rendered, Error> {
        let work = self.work_dir()?;
        let work = work.path();
        let preview = work.join("preview.jpg");
        self.thumbnail(input, &preview, &PREVIEW, work).await?;
        // Both are already oriented and in sRGB, so smaller renderings start from them.
        let thumbnail = work.join("thumbnail.jpg");
        self.thumbnail(&preview, &thumbnail, &THUMBNAIL, work).await?;
        let small = self.pixels(&thumbnail, &[THUMBHASH_EDGE.to_string().as_str(), "--size", "down"]).await?;
        let thumbhash = thumbhash::rgba_to_thumb_hash(small.width, small.height, &small.rgba());
        let edge = phash::SIZE.to_string();
        let tiny = self.pixels(&thumbnail, &[&edge, "--height", &edge, "--size", "force"]).await?;
        let grey: [u8; phash::SIZE * phash::SIZE] = tiny
            .grey()
            .try_into()
            .map_err(|_| Error::Output { tool: Tool::Vips, message: "the hash rendering has the wrong size".into() })?;
        persist(&preview, out.preview, private()).await?;
        persist(&thumbnail, out.thumbnail, private()).await?;
        Ok(Rendered { thumbhash, perceptual_hash: PerceptualHash::from_grey(&grey) })
    }

    /// Writes a JPEG that fits `size`: shrunk on load, never enlarged, oriented, converted to
    /// sRGB, transparency flattened onto white, all metadata dropped.
    async fn thumbnail(&self, input: &Path, output: &Path, size: &Size, work: &Path) -> Result<(), Error> {
        let mut target = output.as_os_str().to_owned();
        target.push(format!("[Q={},keep=none,optimize_coding,background=255]", size.quality));
        let mut args = vec![OsString::from("thumbnail"), vips_input(input)?, target, size.edge.to_string().into()];
        args.extend(strings(&["--size", "down", "--export-profile", "srgb", "--fail-on", "truncated"]));
        self.vips(&args, Reach { read: &[input], work: Some(work) }, VIPS_TIMEOUT).await.map(drop)
    }

    /// A small rendering as raw pixels, read from vips' standard output.
    async fn pixels(&self, input: &Path, options: &[&str]) -> Result<Pixels, Error> {
        let mut args = vec![OsString::from("thumbnail"), vips_input(input)?, ".ppm".into()];
        args.extend(strings(options));
        let output = self.vips(&args, Reach { read: &[input], work: None }, VIPS_TIMEOUT).await?;
        netpbm::parse(&output).ok_or_else(|| Error::Output { tool: Tool::Vips, message: "unreadable PPM".into() })
    }

    pub(crate) async fn vips(&self, args: &[OsString], reach: Reach<'_>, timeout: Duration) -> Result<Vec<u8>, Error> {
        let envs = [("VIPS_CONCURRENCY", self.limits.threads_per_job.to_string())];
        self.runner
            .run(Run {
                tool: Tool::Vips,
                program: &self.tools.vips,
                reach,
                args,
                envs: &envs,
                share: Share::default(),
                timeout,
            })
            .await
    }

    async fn ffmpeg(&self, args: &[OsString], source: &Path, work: &Path, timeout: Duration) -> Result<(), Error> {
        let reach = Reach { read: &[source], work: Some(work) };
        let run = Run {
            tool: Tool::Ffmpeg,
            program: &self.tools.ffmpeg,
            reach,
            args,
            envs: &[],
            share: Share::default(),
            timeout,
        };
        self.runner.run(run).await.map(drop)
    }

    /// The file to render a RAW from: its embedded JPEG with the RAW's orientation, or the decoded
    /// RAW. Intermediate files go to `work`.
    pub(crate) async fn raw_input(&self, source: &Path, metadata: &Metadata, work: &Path) -> Result<PathBuf, Error> {
        if let Some(tag) = embedded_jpeg(&metadata.raw) {
            let run = Run {
                tool: Tool::ExifTool,
                program: &self.tools.exiftool,
                reach: Reach { read: &[source], work: None },
                args: &[OsString::from("-b"), format!("-{tag}").into(), source.into()],
                envs: &[],
                share: Share::default(),
                timeout: EXTRACT_TIMEOUT,
            };
            let jpeg = self.runner.run(run).await?;
            if jpeg.starts_with(&[0xff, 0xd8]) {
                let path = work.join("embedded.jpg");
                tokio::fs::write(&path, &jpeg).await?;
                let embedded = self.read(&path).await?;
                if large_enough(&embedded.parsed, &metadata.parsed) {
                    let orientation = metadata.parsed.orientation.exif();
                    if Tags::new(&embedded.raw).integer(&["IFD0:Orientation"]).unwrap_or(1) != orientation {
                        self.exiftool.write_orientation(&path, orientation).await?;
                    }
                    return Ok(path);
                }
            }
        }
        self.decode_raw(source, metadata, work).await
    }

    /// Decodes a RAW with vips' `ImageMagick` loader. vips' own TIFF loader would take TIFF-based
    /// RAWs and return only their small preview; the format prefix makes `ImageMagick` use its RAW
    /// coder although content-addressed originals have no extension.
    async fn decode_raw(&self, source: &Path, metadata: &Metadata, work: &Path) -> Result<PathBuf, Error> {
        let extension = Tags::new(&metadata.raw)
            .string(&["File:FileTypeExtension"])
            .filter(|extension| !extension.is_empty() && extension.bytes().all(|byte| byte.is_ascii_alphanumeric()))
            .ok_or_else(|| Error::Unsupported { mime_type: metadata.parsed.mime_type.clone() })?;
        // ImageMagick reads a trailing `[...]` as a frame or size selection.
        if source.as_os_str().as_encoded_bytes().ends_with(b"]") {
            return Err(Error::UnsafePath { path: source.to_path_buf() });
        }
        let mut input = OsString::from(format!("{extension}:"));
        input.push(source);
        let output = work.join("decoded.v");
        let args = [OsString::from("magickload"), input, output.clone().into()];
        self.vips(&args, Reach { read: &[source], work: Some(work) }, RAW_DECODE_TIMEOUT).await?;
        Ok(output)
    }

    async fn poster(&self, source: &Path, probe: &Probe, work: &Path, seek: f64) -> Result<(), Error> {
        let mut args = strings(&["-nostdin", "-hide_banner", "-loglevel", "error"]);
        args.extend(strings(self.video_input()));
        args.push("-ss".into());
        args.push(format!("{seek:.3}").into());
        args.push("-i".into());
        args.push(ffmpeg_file(source));
        args.extend(strings(&["-map", "0:V:0", "-frames:v", "1"]));
        if let Some(hdr) = probe.hdr {
            args.push("-vf".into());
            args.push(tone_map(hdr, true).into());
        }
        if self.runner.strangers {
            args.extend(strings(&["-threads", "1"]));
        }
        args.extend(strings(&["-q:v", "2", "-update", "1", "-y", "-f", "image2"]));
        args.push(ffmpeg_file(&work.join(POSTER)));
        self.ffmpeg(&args, source, work, POSTER_TIMEOUT).await
    }
}

/// How long making a light version may take. Generous for a Raspberry Pi's CPU that has other work first; a stuck
/// encode still ends.
fn encoding_time(length: Option<Duration>) -> Duration {
    length.map_or(Duration::from_secs(6 * 3600), |length| {
        Duration::from_secs(300).saturating_add(length.saturating_mul(60))
    })
}

/// The options that encode the picture of a light version.
fn encoding(probe: &Probe) -> Vec<OsString> {
    let (width, height) = transcode_size(probe.width, probe.height);
    let mut filters = Vec::new();
    if probe.frame_rate.is_some_and(|rate| rate > MAX_FRAME_RATE) {
        filters.push(format!("fps={MAX_FRAME_RATE}"));
    }
    // Scaled first, a video in 4K has a quarter of the pixels to tone-map.
    filters.push(format!("scale={width}:{height}"));
    filters.extend(probe.hdr.map(|hdr| tone_map(hdr, false)));
    let rate = light_bit_rate(width, height).to_string();
    let key_frames = format!("expr:gte(t,n_forced*{KEY_FRAME_SECONDS})");
    let mut args = strings(&["-vf", &filters.join(",")]);
    args.extend(strings(&["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p"]));
    // A buffer of one second lets no scene hold up the beginning.
    args.extend(strings(&["-maxrate", &rate, "-bufsize", &rate, "-force_key_frames", &key_frames]));
    if probe.hdr.is_some() {
        args.extend(strings(&["-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]));
    }
    args
}

pub(crate) fn strings(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// The largest embedded JPEG as exiftool's `Group:Tag`, judged by the byte count exiftool reports
/// in place of binary data.
fn embedded_jpeg(raw: &Map<String, Value>) -> Option<&str> {
    Tags::new(raw)
        .with_tags(EMBEDDED_JPEGS)
        .filter(|(key, _)| key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b':' || byte == b'-'))
        .filter_map(|(key, value)| {
            let bytes = value.as_str()?.strip_prefix("(Binary data ")?.split_once(' ')?.0.parse::<u64>().ok()?;
            Some((bytes, key))
        })
        .max()
        .map(|(_, key)| key)
}

/// Whether an embedded JPEG can stand in for the RAW: its long edge reaches the preview's, or the
/// RAW's own when that is smaller.
fn large_enough(embedded: &Parsed, raw: &Parsed) -> bool {
    let long_edge = |parsed: &Parsed| parsed.width.zip(parsed.height).map(|(width, height)| width.max(height));
    let needed = long_edge(raw).map_or(PREVIEW.edge, |edge| edge.min(PREVIEW.edge));
    long_edge(embedded).is_some_and(|edge| edge >= needed)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::metadata::parse;

    fn object(value: &Value) -> Map<String, Value> {
        value.as_object().cloned().expect("the sample is an object")
    }

    #[test]
    fn the_largest_embedded_jpeg_is_chosen() {
        let raw = object(&json!({
            "IFD0:PreviewImage": "(Binary data 400000 bytes, use -b option to extract)",
            "SubIFD2:JpgFromRaw": "(Binary data 4500000 bytes, use -b option to extract)",
            "IFD1:ThumbnailImage": "(Binary data 9000000 bytes, use -b option to extract)",
            "Nikon:OtherImage": "not binary",
        }));
        assert_eq!(embedded_jpeg(&raw), Some("SubIFD2:JpgFromRaw"));
        assert_eq!(embedded_jpeg(&object(&json!({"IFD1:ThumbnailImage": "(Binary data 9 bytes)"}))), None);
        let odd_group =
            object(&json!({"Odd Group:PreviewImage": "(Binary data 400000 bytes, use -b option to extract)"}));
        assert_eq!(embedded_jpeg(&odd_group), None);
    }

    fn image(width: u32, height: u32) -> Parsed {
        let mut parsed = parse(&object(&json!({"File:MIMEType": "image/jpeg"}))).expect("an image");
        parsed.width = Some(width);
        parsed.height = Some(height);
        parsed
    }

    #[test]
    fn an_embedded_jpeg_must_reach_the_preview_size() {
        let raw = image(6048, 4024);
        assert!(large_enough(&image(6048, 4024), &raw));
        assert!(large_enough(&image(2048, 1365), &raw));
        assert!(large_enough(&image(1365, 2048), &raw));
        assert!(!large_enough(&image(1616, 1080), &raw));
        assert!(large_enough(&image(1600, 1200), &image(1600, 1200)), "a small RAW needs no more than itself");
        let mut unknown = image(0, 0);
        unknown.width = None;
        assert!(!large_enough(&unknown, &raw));
        assert!(large_enough(&image(2048, 1536), &unknown));
    }
}
