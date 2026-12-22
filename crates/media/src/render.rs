//! Thumbnails, previews and hashes.

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use crate::Media;
use crate::error::{Error, Tool};
use crate::files::{persist, regular_file, temp_beside, vips_input};
use crate::netpbm::{self, Pixels};
use crate::phash::{self, PerceptualHash};
use crate::process::run;

const VIPS_TIMEOUT: Duration = Duration::from_secs(120);
struct Size {
    edge: u32,
    quality: u8,
}

const PREVIEW: Size = Size { edge: 2048, quality: 85 };
const THUMBNAIL: Size = Size { edge: 512, quality: 80 };
/// thumbhash takes at most 100 x 100 pixels.
const THUMBHASH_EDGE: u32 = 100;

/// Where the derived images go. The directories must exist; each file is written to a temporary
/// name beside it and renamed into place when complete.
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
    pub async fn render_image(&self, source: &Path, out: Renditions<'_>) -> Result<Rendered, Error> {
        let source = regular_file(source).await?;
        self.render_from(&source, out).await
    }

    async fn render_from(&self, input: &Path, out: Renditions<'_>) -> Result<Rendered, Error> {
        let preview = temp_beside(out.preview, ".jpg")?;
        self.thumbnail(input, &preview, &PREVIEW).await?;
        // Both are already oriented and in sRGB, so smaller renderings start from them.
        let thumbnail = temp_beside(out.thumbnail, ".jpg")?;
        self.thumbnail(&preview, &thumbnail, &THUMBNAIL).await?;
        let small = self.pixels(&thumbnail, &[THUMBHASH_EDGE.to_string().as_str(), "--size", "down"]).await?;
        let thumbhash = thumbhash::rgba_to_thumb_hash(small.width, small.height, &small.rgba());
        let edge = phash::SIZE.to_string();
        let tiny = self.pixels(&thumbnail, &[&edge, "--height", &edge, "--size", "force"]).await?;
        let grey: [u8; phash::SIZE * phash::SIZE] = tiny
            .grey()
            .try_into()
            .map_err(|_| Error::Output { tool: Tool::Vips, message: "the hash rendering has the wrong size".into() })?;
        persist(preview, out.preview).await?;
        persist(thumbnail, out.thumbnail).await?;
        Ok(Rendered { thumbhash, perceptual_hash: PerceptualHash::from_grey(&grey) })
    }

    /// Writes a JPEG that fits `size`: shrunk on load, never enlarged, oriented, converted to
    /// sRGB, transparency flattened onto white, all metadata dropped.
    async fn thumbnail(&self, input: &Path, output: &Path, size: &Size) -> Result<(), Error> {
        let mut target = output.as_os_str().to_owned();
        target.push(format!("[Q={},keep=none,optimize_coding,background=255]", size.quality));
        let mut args = vec![OsString::from("thumbnail"), vips_input(input)?, target, size.edge.to_string().into()];
        args.extend(strings(&["--size", "down", "--export-profile", "srgb", "--fail-on", "truncated"]));
        self.vips(&args, VIPS_TIMEOUT).await.map(drop)
    }

    /// A small rendering as raw pixels, read from vips' standard output.
    async fn pixels(&self, input: &Path, options: &[&str]) -> Result<Pixels, Error> {
        let mut args = vec![OsString::from("thumbnail"), vips_input(input)?, ".ppm".into()];
        args.extend(strings(options));
        let output = self.vips(&args, VIPS_TIMEOUT).await?;
        netpbm::parse(&output).ok_or_else(|| Error::Output { tool: Tool::Vips, message: "unreadable PPM".into() })
    }

    async fn vips(&self, args: &[OsString], timeout: Duration) -> Result<Vec<u8>, Error> {
        let threads = self.limits.threads_per_job.to_string();
        run(Tool::Vips, &self.tools.vips, args, &[("VIPS_CONCURRENCY", threads)], timeout).await
    }
}

fn strings(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}
