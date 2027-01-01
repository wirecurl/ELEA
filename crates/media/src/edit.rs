//! Edited photos, drawn from the original as [`PhotoEdit`] defines them.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use elea_color::{
    Corners, Cube, Develop, Grains, LocalLight, Lut, MaskLayer, Needs, Relight, Rendering, Space, Subject, beside_light,
};
use elea_detail::{Amounts, Detail};
use elea_protocol::{PhotoEdit, PixelArea, Projection, RedEye, RetouchSpot};
use elea_retouch::{Eye, Spot};

use crate::Media;
use crate::confine::Reach;
use crate::error::Error;
use crate::files::{persist, private, regular_file, vips_input};
use crate::light::{Codes, SensorData};
use crate::metadata::Metadata;
use crate::raster::{Depth, Kind, Profile, Raster};
use crate::raw_picture::RawProcess;
use crate::render::{PREVIEW, Renditions, VIPS_TIMEOUT, strings};

/// The full-size JPEG is what an edited photo is downloaded as: colour in full resolution and no loss one can see.
pub(crate) const FULL_QUALITY: u8 = 92;

/// What an edit is drawn on.
#[derive(Debug, Clone, Copy)]
pub struct Start<'a> {
    /// How the picture of a RAW is made.
    pub process: RawProcess,
    /// What the picture comes from, when the edit starts from that.
    pub data: Option<SensorData<'a>>,
}

/// What an edit only names, as it is kept apart from it.
#[derive(Debug, Clone, Default)]
pub struct Named {
    /// The table of its look, when that is an imported one.
    pub look: Option<Arc<Cube>>,
    /// The subjects its masks are of, by the names of their maps.
    pub subjects: HashMap<String, Subject>,
}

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
    ///
    /// `named` has all that `edit` names, or nothing is drawn.
    pub async fn render_edit(
        &self,
        source: &Path,
        metadata: &Metadata,
        start: Start<'_>,
        edit: &PhotoEdit,
        named: &Named,
        out: EditedFiles<'_>,
    ) -> Result<EditedPicture, Error> {
        let needs = Needs::of(&edit.adjustments, edit.masks());
        let detail = Detail::new(&Amounts::from(&edit.adjustments), 1.0);
        // Without the light it would be the same, only later.
        let data = start.data.filter(|_| Relight::is_asked_for(&edit.adjustments, edit.masks()));
        let of_picture = if data.is_some() { beside_light(&edit.adjustments) } else { edit.adjustments.clone() };
        let develop = (needs.masks || data.is_some() || !edit.adjustments.without_detail().is_neutral())
            .then(|| Develop::new(&of_picture, named.look.clone()))
            .transpose()?;
        let work = self.work_dir()?;
        let mut steps = Steps::of(self, source, metadata, start.process, work.path()).await?;
        steps.run("autorot", &[]).await?;
        let Raster { width: source_width, height: source_height, .. } = raster_of(&steps.picture).await?;
        let light = match data {
            Some(data) => {
                steps.bring_into_known_space().await?;
                Some(Light { codes: steps.light(data).await?, rendering: data.origin.rendering() })
            }
            None => None,
        };
        if !edit.retouch().is_empty() {
            steps.bring_into_known_space().await?;
            steps.heal(&steps.picture, edit.retouch()).await?;
            // Or what a spot covers would come back with the light under it.
            if let Some(light) = &light {
                steps.heal(&light.codes, edit.retouch()).await?;
            }
        }
        if !edit.eyes().is_empty() {
            steps.bring_into_known_space().await?;
            steps.darken(edit.eyes()).await?;
        }
        if let Some(detail) = detail {
            steps.bring_into_known_space().await?;
            steps.refine(detail).await?;
        }
        let mut develop = match develop {
            Some(develop) => Some((develop, steps.bring_into_known_space().await?)),
            None => None,
        };
        // Some settings depend on what is where in the whole photo. All others wait until less of it is left.
        if (light.is_some() || !needs.nothing())
            && let Some((develop, space)) = develop.take()
        {
            steps.develop(develop, edit, named, light, space).await?;
        }
        let (turned_width, turned_height) = edit.turned(source_width, source_height);
        let crop = edit.crop_of(turned_width, turned_height);
        let full = work.path().join("full.jpg");
        let mut last = if edit.tilt().is_some() {
            steps.draw(edit, (source_width, source_height), crop).await?;
            None
        } else {
            Some(steps.turn(edit, crop, (turned_width, turned_height)).await?)
        };
        let corners = Corners::new(&edit.adjustments.vignette, (crop.width, crop.height));
        let grains = Grains::new(&edit.adjustments.grain, (crop.width, crop.height));
        if develop.is_some() || corners.is_some() || grains.is_some() {
            if let Some((step, args)) = last.take() {
                steps.run(step, &args.iter().map(String::as_str).collect::<Vec<_>>()).await?;
            }
            if let Some((develop, space)) = develop {
                steps.develop(develop, edit, named, None, space).await?;
            }
            if corners.is_some() || grains.is_some() {
                steps.finish(corners, grains).await?;
            }
        }
        let (step, args) = last.unwrap_or(("copy", Vec::new()));
        steps.save(step, &args, &full, FULL_QUALITY).await?;
        let rendered = self.render_from(&full, out.renditions).await?;
        persist(&full, out.full, private()).await?;
        Ok(EditedPicture {
            source_width,
            source_height,
            width: crop.width,
            height: crop.height,
            thumbhash: rendered.thumbhash,
        })
    }

    /// Makes an image a JPEG in full size, upright, for clients that cannot read its file. `out` is as
    /// [`EditedFiles::full`] is.
    pub async fn render_unedited(
        &self,
        source: &Path,
        metadata: &Metadata,
        raw: RawProcess,
        out: &Path,
    ) -> Result<(), Error> {
        let work = self.work_dir()?;
        let full = work.path().join("full.jpg");
        Steps::of(self, source, metadata, raw, work.path()).await?.save("autorot", &[], &full, FULL_QUALITY).await?;
        persist(&full, out, private()).await
    }

    /// Makes a preview of an image in Display P3, in which [`Media::render_edit`] draws it. An image that is drawn in
    /// sRGB gets none, as its other preview has all its colours. Returns whether it made one. `out` is as
    /// [`EditedFiles::full`] is.
    pub async fn render_wide_preview(
        &self,
        source: &Path,
        metadata: &Metadata,
        raw: RawProcess,
        out: &Path,
    ) -> Result<bool, Error> {
        let work = self.work_dir()?;
        let mut steps = Steps::of(self, source, metadata, raw, work.path()).await?;
        steps.run("thumbnail", &["--size=down", &PREVIEW.edge.to_string()]).await?;
        if steps.bring_into_known_space().await? == Space::Srgb {
            return Ok(false);
        }
        let preview = work.path().join("preview.jpg");
        steps.save("copy", &[], &preview, PREVIEW.quality).await?;
        persist(&preview, out, private()).await?;
        Ok(true)
    }
}

/// The light under a picture.
struct Light<'a> {
    codes: PathBuf,
    rendering: &'a Rendering,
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
pub(crate) struct Steps<'a> {
    pub media: &'a Media,
    pub dir: &'a Path,
    pub picture: PathBuf,
    count: u8,
}

impl<'a> Steps<'a> {
    /// No step yet on the picture of `source`.
    pub async fn of(
        media: &'a Media,
        source: &Path,
        metadata: &Metadata,
        raw: RawProcess,
        dir: &'a Path,
    ) -> Result<Self, Error> {
        let source = regular_file(source).await?;
        let picture =
            if metadata.parsed.camera_raw { media.raw_input(&source, metadata, raw, dir).await?.path } else { source };
        Ok(Self::on(media, picture, dir))
    }

    /// No step yet on a picture that vips reads as it is.
    pub fn on(media: &'a Media, picture: PathBuf, dir: &'a Path) -> Self {
        Self { media, dir, picture, count: 0 }
    }

    pub async fn run(&mut self, operation: &str, args: &[&str]) -> Result<(), Error> {
        let output = self.next();
        self.apply(operation, &strings(args), output.clone().into()).await?;
        self.take(output).await
    }

    /// Mirrors the picture and turns it by quarters. What is left to do is one step of vips, which straightens and crops
    /// it.
    async fn turn(
        &mut self,
        edit: &PhotoEdit,
        crop: PixelArea,
        (width, height): (u32, u32),
    ) -> Result<(&'static str, Vec<String>), Error> {
        if edit.mirrored {
            self.run("flip", &["horizontal"]).await?;
        }
        match edit.quarter_turns {
            0 => {}
            1 => self.run("rot", &["d90"]).await?,
            2 => self.run("rot", &["d180"]).await?,
            _ => self.run("rot", &["d270"]).await?,
        }
        let margin = margin(edit, crop, width, height);
        if margin > 0 {
            let size = [width, height].map(|side| (side + 2 * margin).to_string());
            let margin = margin.to_string();
            self.run("embed", &[&margin, &margin, &size[0], &size[1], "--extend=copy"]).await?;
        }
        Ok(cut(edit, crop, width, height, margin))
    }

    /// Draws what `edit` leaves of the picture of `width` x `height` pixels in perspective, for which vips has no step
    /// that does without a map as large as many pictures.
    async fn draw(&mut self, edit: &PhotoEdit, (width, height): (u32, u32), crop: PixelArea) -> Result<(), Error> {
        let mut raster = raster_of(&self.picture).await?;
        if raster.has_transparency() {
            self.run("flatten", &["--background=255"]).await?;
            raster = raster_of(&self.picture).await?;
        }
        if raster.depth.is_none() || !matches!(raster.channels, 1 | 3 | 4) {
            self.bring_into_known_space().await?;
            raster = raster_of(&self.picture).await?;
        }
        let source = Projection::shift(f64::from(crop.left), f64::from(crop.top))
            .then(&edit.source(f64::from(width), f64::from(height)));
        let output = self.next();
        let (picture, target) = (self.picture.clone(), output.clone());
        let threads = self.media.limits.threads_awaited.get();
        blocking(move || raster.draw(&picture, &source, (crop.width, crop.height), &target, threads)).await?;
        self.take(output).await
    }

    /// Where the next step leaves its picture.
    fn next(&self) -> PathBuf {
        self.dir.join(format!("step-{}.v", self.count))
    }

    /// Goes on with the picture a step left in `output`.
    async fn take(&mut self, output: PathBuf) -> Result<(), Error> {
        // The original is not a step's own.
        if self.count > 0 {
            tokio::fs::remove_file(&self.picture).await?;
        }
        self.picture = output;
        self.count += 1;
        Ok(())
    }

    /// Makes the picture one of three channels in a space that light and colour are defined in. A photo in another one
    /// goes to Display P3, which holds nearly all that cameras write.
    pub async fn bring_into_known_space(&mut self) -> Result<Space, Error> {
        let mut raster = raster_of(&self.picture).await?;
        if raster.has_transparency() {
            self.run("flatten", &["--background=255"]).await?;
            raster = raster_of(&self.picture).await?;
        }
        let picture = self.picture.clone();
        let profile = blocking(move || raster.profile(&picture)).await?;
        let plain = raster.kind == Kind::Rgb && raster.channels == 3 && raster.depth.is_some();
        match profile {
            Some(Profile::Known(space)) if plain => Ok(space),
            None if plain => Ok(Space::Srgb),
            None if raster.kind != Kind::Cmyk => {
                self.run("colourspace", &["srgb"]).await?;
                Ok(Space::Srgb)
            }
            _ => {
                let (output, space) = if matches!(raster.kind, Kind::Grey | Kind::Cmyk) {
                    ("srgb", Space::Srgb)
                } else {
                    ("p3", Space::DisplayP3)
                };
                let depth = if raster.depth == Some(Depth::Sixteen) { "--depth=16" } else { "--depth=8" };
                self.run("icc_transform", &[output, "--embedded", "--input-profile=cmyk", depth]).await?;
                Ok(space)
            }
        }
    }

    /// Draws spots into a picture, which is a file of the steps' own and has three channels.
    async fn heal(&self, picture: &Path, spots: &[RetouchSpot]) -> Result<(), Error> {
        let (picture, dir) = (picture.to_owned(), self.dir.to_owned());
        let spots: Vec<_> = spots.iter().map(Spot::from).collect();
        let threads = self.media.limits.threads_awaited.get();
        blocking(move || Raster::read(&picture)?.heal(&picture, &spots, &dir, threads)).await
    }

    /// Darkens red eyes in the picture, which is a file of the steps' own and has three channels.
    async fn darken(&self, eyes: &[RedEye]) -> Result<(), Error> {
        let picture = self.picture.clone();
        let eyes: Vec<_> = eyes.iter().map(Eye::from).collect();
        blocking(move || Raster::read(&picture)?.darken(&picture, &eyes)).await
    }

    /// Takes noise out of the picture, which has three channels, and sharpens it.
    async fn refine(&mut self, detail: Detail) -> Result<(), Error> {
        let output = self.next();
        let (picture, target) = (self.picture.clone(), output.clone());
        let threads = self.media.limits.threads_awaited.get();
        blocking(move || Raster::read(&picture)?.refine(&picture, &detail, &target, threads)).await?;
        self.take(output).await
    }

    /// Changes light and colour of the picture, which is a file of the steps' own, as `edit` says. `develop` was
    /// made of its settings of the whole photo, and `named` is what those name. With `light`, `develop` is
    /// [`beside_light`].
    async fn develop(
        &self,
        develop: Develop,
        edit: &PhotoEdit,
        named: &Named,
        light: Option<Light<'_>>,
        space: Space,
    ) -> Result<(), Error> {
        let (adjustments, masks) = (edit.adjustments.clone(), edit.masks().to_vec());
        let Named { look, subjects } = named.clone();
        let picture = self.picture.clone();
        let threads = self.media.limits.threads_awaited.get();
        let light = light.map(|Light { codes, rendering }| (codes, rendering.clone()));
        blocking(move || {
            let lut = Lut::new(&develop, space, Lut::SIZE);
            let raster = Raster::read(&picture)?;
            let needs = Needs::of(&adjustments, &masks);
            if needs.nothing() && light.is_none() {
                return raster.change(&picture, threads, |depth, pixels, _| {
                    match depth {
                        Depth::Eight => lut.apply_8(pixels),
                        Depth::Sixteen => lut.apply_16(pixels),
                    }
                    Ok(())
                });
            }
            let surveyed = raster.survey(&picture, space, needs, &subjects)?;
            let full = (raster.width, raster.height);
            let rendering = light.as_ref().map(|(_, rendering)| rendering);
            let subjects = surveyed.subjects();
            let masks =
                MaskLayer::all(&masks, &adjustments, look.as_ref(), rendering, space, Lut::SIZE, full, subjects)?;
            let local = LocalLight::new(&adjustments, space, &lut, &masks, surveyed.maps(), full);
            let Some((codes, rendering)) = &light else {
                return raster.change(&picture, threads, |depth, pixels, first| {
                    match depth {
                        Depth::Eight => local.apply_8(pixels, first),
                        Depth::Sixteen => local.apply_16(pixels, first),
                    }
                    Ok(())
                });
            };
            let relight = Relight::new(rendering, space, &adjustments).map(|relight| relight.table(Lut::SIZE));
            let local = local.relit(relight.as_ref());
            let codes = Codes::of(codes)?;
            raster.change(&picture, threads, |depth, pixels, first| {
                let count = pixels.len() / if depth == Depth::Eight { 3 } else { 6 };
                let codes = codes.read(first, count)?;
                match depth {
                    Depth::Eight => local.relight_8(pixels, &codes, first),
                    Depth::Sixteen => local.relight_16(pixels, &codes, first),
                }
                Ok(())
            })
        })
        .await
    }

    /// Changes the corners of the picture, which is a file of the steps' own and has its last size, and lays grain over
    /// it.
    async fn finish(&self, corners: Option<Corners>, grains: Option<Grains>) -> Result<(), Error> {
        let picture = self.picture.clone();
        let threads = self.media.limits.threads_awaited.get();
        blocking(move || {
            Raster::read(&picture)?.change(&picture, threads, |depth, pixels, first| {
                if let Some(corners) = &corners {
                    match depth {
                        Depth::Eight => corners.apply_8(pixels, 3, first),
                        Depth::Sixteen => corners.apply_16(pixels, first),
                    }
                }
                if let Some(grains) = &grains {
                    match depth {
                        Depth::Eight => grains.apply_8(pixels, 3, first),
                        Depth::Sixteen => grains.apply_16(pixels, first),
                    }
                }
                Ok(())
            })
        })
        .await
    }

    pub async fn save(&self, operation: &str, args: &[String], output: &Path, quality: u8) -> Result<(), Error> {
        // Without `optimize_coding`, for which libjpeg holds the whole picture in memory.
        self.save_as(operation, args, output, &format!("[Q={quality},keep=icc,background=255]")).await
    }

    pub async fn save_as(&self, operation: &str, args: &[String], output: &Path, options: &str) -> Result<(), Error> {
        let mut target = output.as_os_str().to_owned();
        target.push(options);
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
        let reach = Reach { read: &[&self.picture], work: Some(self.dir) };
        self.media.vips(&all, reach, VIPS_TIMEOUT).await.map(drop)
    }
}

pub(crate) async fn raster_of(picture: &Path) -> Result<Raster, Error> {
    let picture = picture.to_owned();
    blocking(move || Raster::read(&picture)).await
}

pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    tokio::task::spawn_blocking(work).await.map_err(io::Error::other)?
}
