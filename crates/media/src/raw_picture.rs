//! The picture of a RAW: the JPEG its camera put into it, or what is developed from the light the sensor saw.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use elea_color::{CameraCurve, SensorColors};
use serde_json::{Map, Value};

use crate::Media;
use crate::confine::{Reach, Share};
use crate::edit::blocking;
use crate::error::{Error, Tool};
use crate::files::{regular_file, vips_input};
use crate::metadata::{Metadata, Orientation, Parsed, Tags};
use crate::process::Run;
use crate::raster::Raster;
use crate::raw::Scale;
use crate::render::{PREVIEW, VIPS_TIMEOUT};

/// A full RAW decode through `ImageMagick` takes seconds even on fast machines.
const RAW_DECODE_TIMEOUT: Duration = Duration::from_secs(600);
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(60);

/// Embedded JPEGs in RAW files, as exiftool names them.
const EMBEDDED_JPEGS: &[&str] = &["JpgFromRaw", "PreviewImage", "OtherImage"];

/// How a RAW without a JPEG that is large enough is developed. Whoever edited a photo did so on the picture one of
/// these made, so what each does never changes; a better one is a further one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawProcess {
    /// As `ImageMagick` leaves it, without any curve.
    Plain,
    /// By [`Media::develop`], with the light of the small JPEG the camera put into the file. Without one that can be read
    /// it is made brighter until a hundredth of a channel is white.
    Developed,
}

/// The picture that a RAW is drawn from.
pub(crate) struct RawPicture {
    pub path: PathBuf,
    /// As [`Rendered::raw`](crate::Rendered::raw).
    pub process: RawProcess,
}

/// The JPEG in a RAW, as a file of its own.
struct Embedded {
    path: PathBuf,
    metadata: Metadata,
    is_readable: bool,
}

impl Media {
    /// Whether this RAW has no JPEG that is large enough, so that what it shows is up to the [`RawProcess`].
    pub async fn needs_developing(&self, source: &Path, metadata: &Metadata) -> Result<bool, Error> {
        let source = regular_file(source).await?;
        let work = self.work_dir()?;
        let embedded = self.embedded(&source, metadata, work.path()).await?;
        Ok(embedded.is_none_or(|jpeg| !large_enough(&jpeg.metadata.parsed, &metadata.parsed)))
    }

    /// What to render a RAW from: its embedded JPEG with the RAW's orientation, or what is developed by `process`, upright.
    /// Intermediate files go to `work`.
    pub(crate) async fn raw_input(
        &self,
        source: &Path,
        metadata: &Metadata,
        process: RawProcess,
        work: &Path,
    ) -> Result<RawPicture, Error> {
        let embedded = self.embedded(source, metadata, work).await?;
        if let Some(Embedded { path, metadata: jpeg, .. }) = &embedded
            && large_enough(&jpeg.parsed, &metadata.parsed)
        {
            let orientation = metadata.parsed.orientation.exif();
            if Tags::new(&jpeg.raw).integer(&["IFD0:Orientation"]).unwrap_or(1) != orientation {
                self.exiftool.write_orientation(path, orientation).await?;
            }
            return Ok(RawPicture { path: path.clone(), process: RawProcess::Plain });
        }
        if process == RawProcess::Developed {
            let jpeg = embedded.filter(|jpeg| jpeg.is_readable).map(|jpeg| jpeg.path);
            if let Some(path) = self.developed(source, jpeg.as_deref(), work).await? {
                return Ok(RawPicture { path, process });
            }
        }
        let path = self.decode_raw(source, metadata, work).await?;
        Ok(RawPicture { path, process: RawProcess::Plain })
    }

    /// The largest JPEG in a RAW, if it has any.
    async fn embedded(&self, source: &Path, metadata: &Metadata, work: &Path) -> Result<Option<Embedded>, Error> {
        let Some(tag) = embedded_jpeg(&metadata.raw) else { return Ok(None) };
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
        if !jpeg.starts_with(&[0xff, 0xd8]) {
            return Ok(None);
        }
        let path = work.join("embedded.jpg");
        tokio::fs::write(&path, &jpeg).await?;
        let metadata = self.read(&path).await?;
        Ok(Some(Embedded { path, metadata, is_readable: is_readable(&jpeg) }))
    }

    /// A RAW as [`RawProcess::Developed`] has it, with the light of `jpeg`; `None` when it cannot be developed.
    async fn developed(&self, source: &Path, jpeg: Option<&Path>, work: &Path) -> Result<Option<PathBuf>, Error> {
        let picture = work.join("developed.v");
        // In full size also for a preview: an edit is drawn on the very picture that its editor showed.
        let developed = match self.develop(source, Scale::Full, &picture).await {
            Err(Error::Undeveloped(_)) => return Ok(None),
            developed => developed?,
        };
        let mut shown = None;
        if let Some(jpeg) = jpeg {
            let path = shown.insert(work.join("embedded.v")).clone();
            // Every JPEG becomes three channels, and one that ends early shows what there is of it.
            let args = ["colourspace".into(), vips_input(jpeg)?, path.into(), "srgb".into()];
            self.vips(&args, Reach { read: &[jpeg], work: Some(work) }, VIPS_TIMEOUT).await?;
        }
        let threads = self.limits.threads_awaited.get();
        let raw = picture.clone();
        blocking(move || {
            let colors = SensorColors::new(developed.full, developed.matrix);
            let raster = Raster::read(&raw)?;
            raster.change(&raw, threads, |_, pixels, _| {
                colors.apply_16(pixels);
                Ok(())
            })?;
            let curve = match shown {
                Some(shown) => CameraCurve::new(&raster.tones(&raw)?, &Raster::read(&shown)?.tones(&shown)?),
                None => CameraCurve::brighter(raster.gain(&raw)?),
            };
            raster.change(&raw, threads, |_, pixels, _| {
                curve.apply_16(pixels);
                Ok(())
            })
        })
        .await?;
        self.upright(picture, developed.orientation, work).await.map(Some)
    }

    /// A picture that lies as the sensor does, turned for display.
    async fn upright(&self, picture: PathBuf, orientation: Orientation, work: &Path) -> Result<PathBuf, Error> {
        let steps: &[[&str; 2]] = match orientation {
            Orientation::Normal => &[],
            Orientation::FlipHorizontal => &[["flip", "horizontal"]],
            Orientation::Rotate180 => &[["rot", "d180"]],
            Orientation::FlipVertical => &[["flip", "vertical"]],
            Orientation::Transpose => &[["rot", "d90"], ["flip", "horizontal"]],
            Orientation::Rotate90 => &[["rot", "d90"]],
            Orientation::Transverse => &[["rot", "d270"], ["flip", "horizontal"]],
            Orientation::Rotate270 => &[["rot", "d270"]],
        };
        let mut picture = picture;
        for [step, way] in steps {
            let turned = work.join(format!("{step}.v"));
            let args = [OsString::from(step), picture.into(), turned.clone().into(), way.into()];
            self.vips(&args, Reach { read: &[], work: Some(work) }, VIPS_TIMEOUT).await?;
            picture = turned;
        }
        Ok(picture)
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

/// Whether libjpeg can read a JPEG: it has 8 bits, none of the rare ways to code, such as the lossless one of sensor data,
/// and the tables that some files keep elsewhere.
fn is_readable(jpeg: &[u8]) -> bool {
    let mut left = jpeg.get(2..).unwrap_or_default();
    let (mut has_tables, mut is_plain) = (false, false);
    while let [0xff, marker, high, low, ..] = *left {
        if marker == 0xff {
            left = &left[1..];
            continue;
        }
        match marker {
            // The picture itself begins.
            0xda => return has_tables && is_plain,
            0xdb => has_tables = true,
            0xc0..=0xc2 => is_plain = left.get(4) == Some(&8),
            _ => {}
        }
        left = left.get(2 + usize::from(u16::from_be_bytes([high, low]))..).unwrap_or_default();
    }
    false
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
    #[test]
    fn only_a_jpeg_that_libjpeg_reads_counts() {
        let segment = |marker: u8, content: &[u8]| {
            let length = u16::try_from(content.len() + 2).expect("short").to_be_bytes();
            [&[0xff, marker], &length[..], content].concat()
        };
        let jpeg = |segments: &[Vec<u8>]| [vec![0xff, 0xd8], segments.concat(), segment(0xda, &[0; 6])].concat();
        let (tables, frame) = (segment(0xdb, &[0; 65]), |marker: u8, bits: u8| segment(marker, &[bits, 0, 9, 0, 9, 3]));
        let told = segment(0xe1, b"Exif");
        assert!(is_readable(&jpeg(&[told.clone(), tables.clone(), vec![0xff], frame(0xc0, 8)])));
        assert!(is_readable(&jpeg(&[frame(0xc2, 8), tables.clone()])));
        assert!(!is_readable(&jpeg(&[tables.clone(), frame(0xc3, 8)])), "lossless");
        assert!(!is_readable(&jpeg(&[tables.clone(), frame(0xc1, 12)])), "12 bits");
        assert!(!is_readable(&jpeg(&[told, frame(0xc0, 8)])), "without tables");
        let whole = jpeg(&[tables, frame(0xc0, 8)]);
        for length in 0..whole.len() - 6 {
            assert!(!is_readable(&whole[..length]) || length >= whole.len() - 8, "{length}");
        }
    }
}
