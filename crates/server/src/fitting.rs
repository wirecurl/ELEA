//! Fits looks and presets to photos, and corrects photos without one. A photo is judged by its thumbnail, in the editor
//! as over a selection: the colours are read from no more pixels than that, so a preview would only take longer.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::thread;

use axum::http::StatusCode;
use elea_color::{Cube, Picture, with_style};
use elea_protocol::{
    AdjustmentMode, Adjustments, CropArea, EDITING, Exposing, PhotoEdit, PhotosAdjustment, PixelArea, newest_process,
};
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use image::DynamicImage;
use image::codecs::jpeg::JpegDecoder;
use rusqlite::Connection;
use tokio::sync::{Semaphore, SemaphorePermit};
use uuid::Uuid;

use crate::db;
use crate::db::edits::Fitted;
use crate::derived::{Derived, Rendition};
use crate::error::Error;
use crate::state::AppState;

/// Photos worked on at once, each of which keeps a processor busy, whoever asked. Half of them stay free for the rest.
static WORKERS: LazyLock<usize> =
    LazyLock::new(|| (thread::available_parallelism().map_or(1, usize::from) / 2).clamp(1, 4));
static FITTING: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(*WORKERS));

/// Waits until there is a processor for one photo.
pub async fn turn() -> Result<SemaphorePermit<'static>, Error> {
    FITTING.acquire().await.map_err(Error::internal)
}

/// The part of a photo that is judged.
#[derive(Debug, Clone)]
pub struct Subject {
    thumbnail: PathBuf,
    part: CropArea,
    /// Whether its edit starts from sensor data.
    from_light: bool,
}

impl Subject {
    /// The part that `edit` shows.
    pub fn new(conn: &Connection, derived: &Derived, asset: Uuid, edit: &PhotoEdit) -> rusqlite::Result<Self> {
        let part = match db::edits::size(conn, asset)? {
            Some((width, height)) => edit.seen(width, height),
            None => CropArea::WHOLE,
        };
        let from_light = edit.raw.is_some_and(|process| process != 0);
        Ok(Self { thumbnail: derived.path(asset, Rendition::Thumbnail), part, from_light })
    }

    /// Its colours, or `None` while there is no thumbnail. Blocks.
    pub fn picture(&self) -> Result<Option<Picture>, Error> {
        let Some(photo) = read(&self.thumbnail).map_err(Error::internal)? else { return Ok(None) };
        let PixelArea { left, top, width, height } = self.part.pixels_of(photo.width(), photo.height());
        let shown = photo.crop_imm(left, top, width, height).into_rgb8();
        let width = usize::try_from(width).map_err(Error::internal)?;
        let picture = Picture::new(shown.as_raw(), width);
        Ok(Some(if self.from_light { picture.with_light() } else { picture }))
    }
}

fn read(path: &Path) -> io::Result<Option<DynamicImage>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let decoder = JpegDecoder::new(BufReader::new(file)).map_err(io::Error::other)?;
    DynamicImage::from_decoder(decoder).map(Some).map_err(io::Error::other)
}

/// `style` on a photo, as [`with_style`] says.
pub fn fit(
    picture: &Picture,
    own: &Adjustments,
    style: &Adjustments,
    imported: Option<&Arc<Cube>>,
    exposing: Exposing,
) -> Result<Adjustments, Error> {
    with_style(picture, own, style, imported, exposing)
        .map_err(|_| Error::bad_request("unknown_look", "the server does not have this look"))
}

/// The table of an imported look in `adjustments`.
pub async fn table(state: &AppState, adjustments: &Adjustments) -> Result<Option<Arc<Cube>>, Error> {
    let Some(sha256) = adjustments.look.as_ref().and_then(|look| look.lut.clone()) else { return Ok(None) };
    let stored = state.store().read(move |conn| Ok::<_, Error>(db::luts::find(conn, &sha256)?)).await?;
    Ok(stored.as_deref().and_then(Cube::from_bytes).map(Arc::new))
}

/// The light and colour of each photo with all of a style, unless `change` lays it on them exactly as it is.
pub async fn fit_each(state: &AppState, user: Uuid, change: &PhotosAdjustment) -> Result<HashMap<Uuid, Fitted>, Error> {
    if change.exact || change.mode == AdjustmentMode::Replace {
        return Ok(HashMap::new());
    }
    let (assets, style) = (change.asset_ids.clone(), change.adjustments.clone());
    let derived = state.derived().clone();
    let subjects = state
        .store()
        .read(move |conn| {
            db::assets::check_editable(conn, user, &assets)?;
            db::edits::check_photos(conn, &assets)?;
            db::edits::check_look(conn, user, &style)?;
            let subject = |asset: Uuid| {
                let shown = db::edits::current(conn, asset)?;
                let (own, edit) = match shown {
                    Some(shown) => (shown.own(), shown.settings),
                    None => (Adjustments::default(), PhotoEdit::none()),
                };
                let exposing = Exposing::of(&own, edit.masks(), newest_process(EDITING));
                Ok::<_, Error>((asset, own, exposing, Subject::new(conn, &derived, asset, &edit)?))
            };
            assets.into_iter().map(subject).collect::<Result<Vec<_>, _>>()
        })
        .await?;
    let style = Arc::new(change.adjustments.clone());
    let imported = table(state, &style).await?;
    let found: Vec<(Uuid, Option<Fitted>)> = stream::iter(subjects)
        .map(|(asset, own, exposing, subject)| {
            let (style, imported) = (Arc::clone(&style), imported.clone());
            async move {
                let imported = if style.is_neutral() { table(state, &own).await? } else { imported };
                let _turn = turn().await?;
                let work = move || {
                    let Some(picture) = subject.picture()? else { return Ok::<_, Error>((asset, None)) };
                    let fitted = fit(&picture, &own, &style, imported.as_ref(), exposing)?;
                    Ok((asset, Some(Fitted { own, fitted })))
                };
                tokio::task::spawn_blocking(work).await.map_err(Error::internal)?
            }
        })
        .buffer_unordered(*WORKERS)
        .try_collect()
        .await?;
    let missing: Vec<Uuid> = found.iter().filter(|(_, fitted)| fitted.is_none()).map(|(asset, _)| *asset).collect();
    if !missing.is_empty() {
        return Err(Error::Assets {
            status: StatusCode::CONFLICT,
            code: "photos_not_ready",
            message: "some photos have no thumbnail yet",
            asset_ids: missing,
        });
    }
    Ok(found.into_iter().filter_map(|(asset, fitted)| Some((asset, fitted?))).collect())
}
