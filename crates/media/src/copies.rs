//! Copies of photos and videos to pass on. Nothing of a file goes into its copy but the picture and the sound: a photo is
//! drawn anew, of a video the two streams are copied. What a copy tells beside that is written into it afterwards.

use std::ffi::OsString;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::time::Duration;

use elea_protocol::Coordinates;
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use crate::Media;
use crate::edit::{FULL_QUALITY, Steps, blocking, raster_of};
use crate::error::{Error, Tool};
use crate::facts::Facts;
use crate::files::{ffmpeg_file, persist, private, regular_file};
use crate::hevc;
use crate::lettering::TextLine;
use crate::metadata::Metadata;
use crate::motion::Clip;
use crate::raster::Raster;
use crate::raw_picture::RawProcess;
use crate::render::strings;
use crate::trim::{CopyFormat, Cut, Recorded, Stream};
use crate::video::{Probe, VideoCodec};

/// Of a copy that is smaller than the photo.
const SMALL_QUALITY: u8 = 90;
/// Longer than any video, for one that does not tell its length.
const TO_THE_END: Duration = Duration::from_secs(366 * 24 * 3600);

/// What the copy of a photo is drawn from.
#[derive(Debug, Clone, Copy)]
pub enum PhotoSource<'a> {
    /// The file the photo came in.
    Original { path: &'a Path, metadata: &'a Metadata, raw: RawProcess },
    /// A JPEG [`Media`] made of it: upright, and with a colour profile at most.
    Made(&'a Path),
}

/// What the copy of a photo is to be like.
#[derive(Debug, Clone, Copy, Default)]
pub struct PhotoCopy<'a> {
    /// The most pixels of a side. A smaller photo keeps its size, as any does without a number.
    pub edge: Option<u32>,
    pub text: Option<&'a TextLine>,
    /// All that the copy tells.
    pub facts: Facts<'a>,
}

/// All that the copy of a video tells.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VideoFacts {
    pub recorded: Option<Recorded>,
    pub position: Option<Coordinates>,
}

impl VideoFacts {
    fn options(self) -> Vec<OsString> {
        let mut options = self.recorded.map(Recorded::options).unwrap_or_default();
        if let Some(Coordinates { latitude, longitude, altitude }) = self.position {
            let altitude = altitude.map(|altitude| format!("{altitude:+08.3}")).unwrap_or_default();
            let place = format!("com.apple.quicktime.location.ISO6709={latitude:+08.4}{longitude:+09.4}{altitude}/");
            options.extend(strings(&["-metadata", &place]));
        }
        options
    }
}

/// Whether the pictures of a video of this codec can go into a copy as they are: it is known where a camera hides what
/// else it knows among them.
#[must_use]
pub fn copies_codec(codec: &VideoCodec) -> bool {
    messages(codec).is_some()
}

/// The filters that take what a camera says out of a stream of `codec`; `None` for one that is not known well enough.
fn messages(codec: &VideoCodec) -> Option<Vec<OsString>> {
    // Among other things camcorders write their position there, with every picture.
    match codec {
        VideoCodec::H264 => Some(strings(&["-bsf:v", "filter_units=remove_types=6"])),
        VideoCodec::Hevc => Some(strings(&["-bsf:v", "filter_units=remove_types=39|40"])),
        VideoCodec::Vp9 => Some(Vec::new()),
        VideoCodec::Other(name) if name == "prores" => Some(Vec::new()),
        VideoCodec::Av1 | VideoCodec::Other(_) => None,
    }
}

/// Copies the bytes of `clip` to a file of their own.
async fn cut_out(source: &Path, clip: Clip, to: &Path) -> Result<(), Error> {
    let mut file = File::open(source).await?;
    file.seek(SeekFrom::Start(clip.offset)).await?;
    tokio::io::copy(&mut file.take(clip.length), &mut File::create(to).await?).await?;
    Ok(())
}

impl Media {
    /// Draws the copy of a photo, an upright JPEG, to `out`.
    pub async fn copy_photo(&self, source: PhotoSource<'_>, copy: PhotoCopy<'_>, out: &Path) -> Result<(), Error> {
        let work = self.work_dir()?;
        let drawn = work.path().join("copy.jpg");
        match (source, copy.edge, copy.text) {
            (PhotoSource::Made(path), None, None) => {
                tokio::fs::copy(regular_file(path).await?, &drawn).await?;
            }
            _ => self.draw_copy(source, copy, work.path(), &drawn).await?,
        }
        self.write_facts(&drawn, &copy.facts).await?;
        persist(&drawn, out, private()).await
    }

    async fn draw_copy(
        &self,
        source: PhotoSource<'_>,
        PhotoCopy { edge, text, .. }: PhotoCopy<'_>,
        work: &Path,
        drawn: &Path,
    ) -> Result<(), Error> {
        let mut steps = match source {
            PhotoSource::Original { path, metadata, raw } => Steps::of(self, path, metadata, raw, work).await?,
            PhotoSource::Made(path) => Steps::on(self, regular_file(path).await?, work),
        };
        match edge {
            // What an input may lack is an option of its own here.
            Some(edge) => {
                steps.run("thumbnail", &["--size=down", "--fail-on=truncated", &edge.to_string()]).await?;
            }
            None => steps.run("autorot", &[]).await?,
        }
        steps.bring_into_known_space().await?;
        if let Some(text) = text {
            let Raster { width, height, .. } = raster_of(&steps.picture).await?;
            let lettering = self.letter(text, (width, height), work).await?;
            let picture = steps.picture.clone();
            let threads = self.limits.threads_per_job.get();
            blocking(move || {
                Raster::read(&picture)?.change(&picture, threads, |depth, pixels, first| {
                    lettering.lay_on(depth, pixels, first);
                    Ok(())
                })
            })
            .await?;
        }
        let quality = if edge.is_some() { SMALL_QUALITY } else { FULL_QUALITY };
        steps.save("copy", &[], drawn, quality).await
    }

    /// Copies the picture and the sound of a video, or of the part `cut` of it, as they were recorded. Returns the kind
    /// of the file, and `None` without one when that cannot be done, as for a codec that is not one of
    /// [`copies_codec`].
    pub async fn copy_video(
        &self,
        source: &Path,
        probe: &Probe,
        cut: Option<Cut>,
        facts: VideoFacts,
        out: &Path,
    ) -> Result<Option<CopyFormat>, Error> {
        if !copies_codec(&probe.video_codec) {
            return Ok(None);
        }
        let whole = Cut { start: Duration::ZERO, end: probe.duration.unwrap_or(TO_THE_END) };
        let work = self.work_dir()?;
        let part = work.path().join("part");
        // Even the whole video may have pictures that it does not show, left over from cutting it on a phone.
        if !self.copy_part(source, probe, cut.unwrap_or(whole), &part).await? {
            return Ok(None);
        }
        let format = probe.copy_format();
        self.pass_streams(&part, &probe.video_codec, format, facts, work.path().join("copy"), out).await?;
        Ok(Some(format))
    }

    /// Copies the picture and the sound of a video that [`transcode`](Self::transcode) or [`trim`](Self::trim) made. It
    /// may have the picture of the original and with it what the camera says there.
    pub async fn copy_light_video(&self, light: &Path, facts: VideoFacts, out: &Path) -> Result<(), Error> {
        let light = regular_file(light).await?;
        let probe = self.probe(&light, None).await?;
        let work = self.work_dir()?;
        self.pass_streams(&light, &probe.video_codec, CopyFormat::Mp4, facts, work.path().join("copy"), out).await
    }

    /// Copies the picture and the sound of a light video, or of the clip inside a motion photo, for whoever may not
    /// learn what else the file tells. One that cannot be copied is made anew.
    pub async fn copy_bare_video(
        &self,
        source: &Path,
        clip: Option<Clip>,
        probe: &Probe,
        out: &Path,
    ) -> Result<(), Error> {
        let source = regular_file(source).await?;
        let work = self.work_dir()?;
        let video = match clip {
            Some(clip) => {
                let alone = work.path().join("clip.mp4");
                cut_out(&source, clip, &alone).await?;
                alone
            }
            None => source,
        };
        match self.copy_video(&video, probe, None, VideoFacts::default(), out).await {
            Ok(Some(_)) => Ok(()),
            Ok(None) | Err(Error::Failed { .. } | Error::Output { .. }) => {
                self.make_light(&video, ffmpeg_file(&video), probe, None, false, out).await
            }
            Err(error) => Err(error),
        }
    }

    async fn pass_streams(
        &self,
        source: &Path,
        codec: &VideoCodec,
        format: CopyFormat,
        facts: VideoFacts,
        copy: PathBuf,
        out: &Path,
    ) -> Result<(), Error> {
        let odd = |message: &str| Error::Output { tool: Tool::Ffmpeg, message: message.into() };
        let filters = messages(codec).ok_or_else(|| odd("a video of a codec that is not copied"))?;
        self.copy(source, 0, filters, facts.options(), format, &copy).await?;
        if *codec == VideoCodec::Hevc {
            let copy = copy.clone();
            blocking(move || Ok(hevc::keep_parameter_sets(&copy)?)).await?;
        }
        for stream in [Stream::Picture, Stream::Sound] {
            let [before, after] = [self.packets(source, stream, true).await?, self.packets(&copy, stream, true).await?];
            if before.packets.len() != after.packets.len() {
                return Err(odd("a copy that lacks a part of the video"));
            }
        }
        persist(&copy, out, private()).await
    }
}
