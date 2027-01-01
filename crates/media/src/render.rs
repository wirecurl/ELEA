//! Thumbnails, previews, hashes, video posters and transcodes.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::Media;
use crate::confine::{Reach, Share};
use crate::error::{Error, Tool};
use crate::files::{ffmpeg_file, ffmpeg_input, persist, private, regular_file, vips_input};
use crate::metadata::Metadata;
use crate::motion::Clip;
use crate::netpbm::{self, Pixels};
use crate::phash::{self, PerceptualHash};
use crate::process::Run;
use crate::raw_picture::RawProcess;
use crate::trim::Cut;
use crate::video::{
    KEY_FRAME_SECONDS, MAX_FRAME_RATE, Probe, key_frames_are_close, light_bit_rate, tone_map, transcode_size,
};

pub(crate) const VIPS_TIMEOUT: Duration = Duration::from_secs(120);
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
    /// How a RAW was developed. That is [`RawProcess::Plain`] too where [`RawProcess::Developed`] was asked for but makes
    /// nothing of it: with a large JPEG, or when [`Media::develop`] refuses it.
    pub raw: RawProcess,
}

impl Media {
    /// Renders an image's thumbnail and preview, oriented and in sRGB, and hashes it.
    ///
    /// A RAW file is rendered from its largest embedded JPEG when that is at least as large as
    /// the preview (or the RAW itself): the camera rendered it from the same exposure, and it
    /// takes a fraction of the time and memory of a full decode. Otherwise the RAW is developed by `raw`.
    pub async fn render_image(
        &self,
        source: &Path,
        metadata: &Metadata,
        raw: RawProcess,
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
        let input = self.raw_input(&source, metadata, raw, work.path()).await?;
        Ok(Rendered { raw: input.process, ..self.render_from(&input.path, out).await? })
    }

    /// Renders an image's preview alone, as [`render_image`](Self::render_image) does.
    pub async fn render_preview(
        &self,
        source: &Path,
        metadata: &Metadata,
        raw: RawProcess,
        preview: &Path,
    ) -> Result<(), Error> {
        let source = regular_file(source).await?;
        let work = self.work_dir()?;
        let input = if metadata.parsed.camera_raw {
            self.raw_input(&source, metadata, raw, work.path()).await?.path
        } else {
            source
        };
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
            Err(Error::Failed { .. } | Error::Output { .. }) if seek > 0.0 => {
                self.poster(&source, probe, work.path(), 0.0).await?;
            }
            result => result?,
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
        Ok(Rendered { thumbhash, perceptual_hash: PerceptualHash::from_grey(&grey), raw: RawProcess::Plain })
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
    pub(crate) async fn pixels(&self, input: &Path, options: &[&str]) -> Result<Pixels, Error> {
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
        let poster = work.join(POSTER);
        args.push(ffmpeg_file(&poster));
        self.ffmpeg(&args, source, work, POSTER_TIMEOUT).await?;
        // Past the last frame, ffmpeg may write nothing and still call it a success.
        if tokio::fs::metadata(&poster).await.map_or(0, |file| file.len()) == 0 {
            return Err(Error::Output { tool: Tool::Ffmpeg, message: "no frame was decoded".into() });
        }
        Ok(())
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
