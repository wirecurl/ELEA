//! Edited photos, drawn from the original as [`PhotoEdit`] defines them.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use elea_protocol::{PhotoEdit, PixelArea};
use tokio::io::AsyncReadExt;

use crate::Media;
use crate::error::{Error, Tool};
use crate::files::{persist, regular_file, temp_beside, vips_input, work_dir_beside};
use crate::metadata::Metadata;
use crate::render::{Renditions, VIPS_TIMEOUT, strings};

/// The full-size JPEG is what an edited photo is downloaded as: colour in full resolution and no loss one can see.
const FULL_QUALITY: u8 = 92;
/// The first bytes of vips' own format, which holds numbers as the machine that writes it does.
const VIPS_MAGIC: [[u8; 4]; 2] = [[0x08, 0xf2, 0xa6, 0xb6], [0xb6, 0xa6, 0xf2, 0x08]];

/// Where the pictures of an edited photo go, under the rules of [`Renditions`].
#[derive(Debug, Clone, Copy)]
pub struct EditedFiles<'a> {
    /// A JPEG in full size with the colour profile of the original and no other metadata.
    pub full: &'a Path,
    pub renditions: Renditions<'a>,
}

/// What was drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditedPicture {
    /// The size of the photo before the edit, as displayed.
    pub source_width: u32,
    pub source_height: u32,
    pub width: u32,
    pub height: u32,
    pub thumbhash: Vec<u8>,
}

impl Media {
    /// Draws an image with `edit`: in full size, and from that a thumbnail and a preview.
    ///
    /// Each step is a run of vips that leaves its picture in a file, uncompressed: vips maps such a file and needs
    /// little memory of its own, however large the photo is.
    pub async fn render_edit(
        &self,
        source: &Path,
        metadata: &Metadata,
        edit: &PhotoEdit,
        out: EditedFiles<'_>,
    ) -> Result<EditedPicture, Error> {
        let source = regular_file(source).await?;
        let work = work_dir_beside(out.full)?;
        let input =
            if metadata.parsed.camera_raw { self.raw_input(&source, metadata, work.path()).await? } else { source };
        let mut steps = Steps { media: self, dir: work.path(), picture: input, count: 0 };
        steps.run("autorot", &[]).await?;
        let (source_width, source_height) = size_of(&steps.picture).await?;
        if edit.mirrored {
            steps.run("flip", &["horizontal"]).await?;
        }
        match edit.quarter_turns {
            0 => {}
            1 => steps.run("rot", &["d90"]).await?,
            2 => steps.run("rot", &["d180"]).await?,
            _ => steps.run("rot", &["d270"]).await?,
        }
        let (turned_width, turned_height) = edit.turned(source_width, source_height);
        let crop = edit.crop_of(turned_width, turned_height);
        let full = temp_beside(out.full, ".jpg")?;
        let margin = margin(edit, crop, turned_width, turned_height);
        if margin > 0 {
            let size = [turned_width, turned_height].map(|side| (side + 2 * margin).to_string());
            let margin = margin.to_string();
            steps.run("embed", &[&margin, &margin, &size[0], &size[1], "--extend=copy"]).await?;
        }
        let (step, args) = cut(edit, crop, turned_width, turned_height, margin);
        steps.save(step, &args, &full).await?;
        let rendered = self.render_from(&full, out.renditions).await?;
        persist(full, out.full).await?;
        Ok(EditedPicture {
            source_width,
            source_height,
            width: crop.width,
            height: crop.height,
            thumbhash: rendered.thumbhash,
        })
    }
}

/// How many pixels a straightened crop reaches over the edge of a picture, which vips would leave black.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "no less than 0 and no more than a side")]
fn margin(edit: &PhotoEdit, crop: PixelArea, width: u32, height: u32) -> u32 {
    if edit.straighten == 0.0 {
        return 0;
    }
    let (width, height) = (f64::from(width), f64::from(height));
    let (left, top) = (f64::from(crop.left), f64::from(crop.top));
    let (right, bottom) = (left + f64::from(crop.width), top + f64::from(crop.height));
    [(left, top), (right, top), (left, bottom), (right, bottom)]
        .into_iter()
        .map(|(x, y)| edit.source_of(x, y, (width, height)))
        .flat_map(|(x, y)| [-x, -y, x - width, y - height])
        .fold(0.0, f64::max)
        .ceil() as u32
}

/// The last step, which straightens and crops a picture that got a `margin` on each side.
fn cut(edit: &PhotoEdit, crop: PixelArea, width: u32, height: u32, margin: u32) -> (&'static str, Vec<String>) {
    let PixelArea { left, top, width: crop_width, height: crop_height } = crop;
    if edit.straighten == 0.0 {
        return ("extract_area", [left, top, crop_width, crop_height].map(|number| number.to_string()).to_vec());
    }
    let (sin, cos) = edit.straighten.to_radians().sin_cos();
    // vips counts from the centre of the first pixel.
    let (x, y) = (f64::from(width - 1) / 2.0, f64::from(height - 1) / 2.0);
    let args = [
        format!("{cos} {} {sin} {cos}", -sin),
        format!("--idx={}", -x - f64::from(margin)),
        format!("--idy={}", -y - f64::from(margin)),
        format!("--odx={x}"),
        format!("--ody={y}"),
        format!("--oarea={left} {top} {crop_width} {crop_height}"),
        "--interpolate=bicubic".into(),
        "--extend=copy".into(),
    ];
    ("affine", args.to_vec())
}

/// Runs of vips, each on the picture the one before left.
struct Steps<'a> {
    media: &'a Media,
    dir: &'a Path,
    picture: PathBuf,
    count: u8,
}

impl Steps<'_> {
    async fn run(&mut self, operation: &str, args: &[&str]) -> Result<(), Error> {
        let output = self.dir.join(format!("step-{}.v", self.count));
        self.apply(operation, &strings(args), output.clone().into()).await?;
        // The original is not a step's own.
        if self.count > 0 {
            tokio::fs::remove_file(&self.picture).await?;
        }
        self.picture = output;
        self.count += 1;
        Ok(())
    }

    async fn save(&self, operation: &str, args: &[String], output: &Path) -> Result<(), Error> {
        let mut target = output.as_os_str().to_owned();
        // Without `optimize_coding`, for which libjpeg holds the whole picture in memory.
        target.push(format!("[Q={FULL_QUALITY},keep=icc,background=255]"));
        self.apply(operation, &args.iter().map(OsString::from).collect::<Vec<_>>(), target).await
    }

    async fn apply(&self, operation: &str, args: &[OsString], output: OsString) -> Result<(), Error> {
        let mut input = vips_input(&self.picture)?;
        if self.count == 0 {
            input = self.picture.clone().into();
            input.push("[fail_on=truncated]");
        }
        // Options may stand anywhere, but a matrix that starts with a minus must not pass for one.
        let (options, values): (Vec<_>, Vec<_>) =
            args.iter().cloned().partition(|arg| arg.as_encoded_bytes().starts_with(b"--"));
        let mut all = vec![OsString::from(operation)];
        all.extend(options);
        all.push("--".into());
        all.extend([input, output]);
        all.extend(values);
        self.media.vips(&all, VIPS_TIMEOUT).await.map(drop)
    }
}

/// The size of a picture in vips' own format, from its header.
async fn size_of(picture: &Path) -> Result<(u32, u32), Error> {
    let mut header = [0; 12];
    tokio::fs::File::open(picture).await?.read_exact(&mut header).await?;
    let [m0, m1, m2, m3, w0, w1, w2, w3, h0, h1, h2, h3] = header;
    if !VIPS_MAGIC.contains(&[m0, m1, m2, m3]) {
        return Err(Error::Output { tool: Tool::Vips, message: "not a picture in vips' format".into() });
    }
    Ok((u32::from_ne_bytes([w0, w1, w2, w3]), u32::from_ne_bytes([h0, h1, h2, h3])))
}
