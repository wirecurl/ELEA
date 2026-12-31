//! Changes from clients, as commands with an id the client made, so that a retry is applied once.

use std::collections::{HashMap, HashSet};

use axum::extract::State;
use axum::http::StatusCode;
use elea_protocol::{
    AdjustmentMode, AlbumAssets, AlbumChangeUndo, AlbumCover, AlbumName, AlbumRuleChange, AlbumSelection,
    ArchiveChange, AssetDisplay, AssetSelection, CaptionChange, CaptureOffsetChange, CaptureTimeChange,
    CaptureTimeShift, Command, CommandRequest, CommandResult, ContentChange, CorrectionUndo, CropArea, DisplayChange,
    DuplicateMerge, EditStep, ErrorBody, FaceAddition, FaceDismissal, FaceIds, FaceMove, FacePlace, FaceSelection,
    FacesOfPerson, FavouriteChange, HidingUndo, Keyword, KeywordChange, LocationChange, PeopleEdit, PeopleMerge,
    PeoplePair, PersonCover, PersonCreate, PersonHiding, PersonName, PersonPhotos, PhotoEditChange, PhotoEditUndo,
    PhotoTurn, PhotoVersionDrop, PhotoVersionKeep, PhotoVersionRename, PinMove, PinSelection, RAW_PROCESS,
    RatingChange, SmartAlbum, StackKeyChange, TripHiding, TripName, VersionRefusal, VideoTrimChange, VideoTrimUndo,
};
use rusqlite::Transaction;
use time::OffsetDateTime;
use uuid::Uuid;

use super::album_rules::album_rule;
use crate::auth::Auth;
use crate::db::corrections::{Field, Moment};
use crate::db::edits::history::Author;
use crate::db::edits::{Fitted, Shown};
use crate::db::people::Frame;
use crate::error::Error;
use crate::extract::Json;
use crate::jobs::{self, CutVideo, Derive, DrawEdit, Job, Priority};
use crate::state::AppState;
use crate::storage::Sha256;
use crate::{captions, db, fitting, validate};

/// What looks again at photos that are out of the trash.
pub(super) const AFTER_RESTORING: [Job; 4] = [Job::FindDuplicates, Job::FindFaces, Job::ReadTexts, Job::ReadCodes];
/// The most assets one command names, and the most faces.
const MAX_ASSETS: usize = 1000;
/// The most people one command merges into another.
const MAX_MERGED: usize = 100;
/// The most keywords one command gives, and as many it takes away.
const MAX_KEYWORDS: usize = 100;
/// The most steps in an editor one command brings.
const MAX_STEPS: usize = 200;
/// The largest command: the steps of an edit are what may be long.
pub(super) const BODY_LIMIT: usize = 1024 * 1024;
/// The shortest side of a frame around a face, as a part of the picture's.
const MIN_FACE_SIDE: f64 = 0.005;
/// How far a frame may reach out of the picture, as adding up fractions does.
const ROUNDING: f64 = 1e-6;
/// The largest UTC offset in use, in seconds.
const MAX_OFFSET: i32 = 14 * 60 * 60;

#[utoipa::path(
    post,
    operation_id = "apply_command",
    path = "/api/commands",
    tag = "commands",
    security(("session" = []), ("device" = [])),
    request_body = CommandRequest,
    responses(
        (status = OK, description = "The command is applied, by this request or an earlier one with the same id", body = CommandResult),
        (status = BAD_REQUEST, description = "`invalid_request`, `invalid_caption`, `invalid_rating`, `invalid_keyword`, `invalid_album_name`, `invalid_album_rule`, `invalid_person_name`, `invalid_face_place`, `invalid_preset_name`, `invalid_version_name`, `invalid_capture_offset`, `invalid_location`, or `invalid_edit` when an edit's numbers are out of range, its crop reaches outside the photo or its style does not lead to it, `unknown_look` when the server does not have its look; `invalid_trim` when a trim does not lie within the video or leaves less than a second of it; `invalid_capture_time` lists in `assetIds` the assets that would be shifted out of range. Nothing changed", body = ErrorBody),
        (status = UNAUTHORIZED, description = "`unauthenticated`", body = ErrorBody),
        (status = FORBIDDEN, description = "`delete_forbidden` lists in `assetIds` the assets of the shared library someone else contributed, `album_entry_forbidden` those others added to an album shared with the user; `album_forbidden` when the user's role in the album does not allow it; also `origin_not_allowed`. Nothing changed", body = ErrorBody),
        (status = NOT_FOUND, description = "`assets_not_found` lists in `assetIds` the assets the user does not see; `album_not_found` when the album is neither the user's nor shared with them; `album_change_not_found` when the user made no such change to an album or it can no longer be undone; `duplicate_group_not_found` when the group is not open or not shown to the user; `person_not_found`, `faces_not_found`, `user_not_found` when criteria name an unknown user, and `face_not_found` when the cover is not a face of the person; `edit_not_found` when there is nothing of the user's to undo; `hiding_not_found` when the user hid nothing with the command that could still be taken back; `correction_not_found` when the user made no such correction or it can no longer be undone, and `photo_edit_not_found` and `video_trim_not_found` likewise; `version_not_found` when the photo has no version of this name, or never showed the state to keep; `place_not_found` when the user sees no photo from the place to pin. Nothing changed", body = ErrorBody),
        (status = CONFLICT, description = "`command_conflict`: another command has this id. `asset_trashed` lists in `assetIds` the assets in the trash, `asset_not_trashed` those not in it, `no_raw` those without a RAW to show, `no_capture_time` those without a capture time to change, `not_a_photo` the videos an edit, what a photo shows or a face to add names, `not_a_video` the photos a trim names, `photos_not_ready` the photos without a thumbnail to fit a style to, `photos_changed` one that was edited while a style was fitted, send that again; `album_exists` when an album has the id; `smart_album` when assets are added to or taken out of an album that fills itself and `not_a_smart_album` when criteria are for one that does not, `criteria_gone` when criteria name something that is gone, `future_photos_not_accepted` when others see the album and `acceptsFuturePhotos` is not set, `album_not_shareable` when they do and the criteria leave something out; `duplicates_changed` when the group shows other assets than the merge names, `caption_conflict` or `capture_conflict` when captions or capture times differ and the merge picks none; `asset_not_stacked` when the asset is in no stack; `another_library` when faces and people are of different libraries, `person_exists` when a person has or had the id; `face_exists` when a face has or had the id, `place_taken` when the photo has another face at the place, `too_many_faces` when users drew 100 in the photo already, `face_not_drawn` when the frame to move is not one a user drew, and `picture_changed` when the photo shows another picture than the place of a face is in, or has a perspective that an edit does not mention; `too_many_pins` when the user pinned 100 already; `version_exists` when another version of the photo has the name and `too_many_versions` when it has 20. Nothing changed", body = ErrorBody),
    )
)]
pub(super) async fn apply(
    State(state): State<AppState>,
    auth: Auth,
    Json(request): Json<CommandRequest>,
) -> Result<axum::Json<CommandResult>, Error> {
    let CommandRequest { id, command } = request;
    if id.get_version_num() != 7 {
        return Err(Error::invalid_request("a command id is a UUIDv7"));
    }
    let payload = serde_json::to_string(&command).map_err(Error::internal)?;
    let digest = Sha256::of(payload.as_bytes()).to_string();
    let kind = kind(&command);
    let command = normalize(command)?;
    let user = auth.user;
    let fitted = match &command {
        // A retry finds its result below, whatever became of the photos.
        Command::AdjustPhotos(change)
            if state.store().read(move |conn| Ok::<_, Error>(db::commands::find(conn, id)?.is_none())).await? =>
        {
            fitting::fit_each(&state, user, change).await?
        }
        _ => HashMap::new(),
    };
    let applied_at = OffsetDateTime::now_utc().replace_nanosecond(0).map_err(Error::internal)?;
    let (result, queued) = state
        .change(move |tx| {
            if let Some(applied) = db::commands::find(tx, id)? {
                if applied.user != user || applied.payload_sha256 != digest {
                    return Err(Error::conflict("command_conflict", "another command has this id"));
                }
                let result = serde_json::from_str(&applied.result).map_err(Error::internal)?;
                return Ok((result, false));
            }
            let Done { queued, version_refused } =
                execute(tx, user, id, &command, &fitted, applied_at.unix_timestamp())?;
            let result = CommandResult { id, applied_at, seq: Some(db::current_seq(tx)?), version_refused };
            let stored = serde_json::to_string(&result).map_err(Error::internal)?;
            db::commands::record(tx, id, user, kind, &digest, &stored, applied_at.unix_timestamp())?;
            Ok((result, queued))
        })
        .await?;
    if queued {
        state.jobs_queued();
    }
    Ok(axum::Json(result))
}

fn kind(command: &Command) -> &'static str {
    match command {
        Command::SetFavourite(_) => "setFavourite",
        Command::SetArchived(_) => "setArchived",
        Command::SetCaption(_) => "setCaption",
        Command::SetRating(_) => "setRating",
        Command::ChangeKeywords(_) => "changeKeywords",
        Command::SetDisplay(_) => "setDisplay",
        Command::SetContent(_) => "setContent",
        Command::Trash(_) => "trash",
        Command::Restore(_) => "restore",
        Command::DeletePermanently(_) => "deletePermanently",
        Command::Hide(_) => "hide",
        Command::UndoHide(_) => "undoHide",
        Command::CreateAlbum(_) => "createAlbum",
        Command::CreateSmartAlbum(_) => "createSmartAlbum",
        Command::SetAlbumRule(_) => "setAlbumRule",
        Command::RenameAlbum(_) => "renameAlbum",
        Command::SetAlbumCover(_) => "setAlbumCover",
        Command::DeleteAlbum(_) => "deleteAlbum",
        Command::AddToAlbum(_) => "addToAlbum",
        Command::RemoveFromAlbum(_) => "removeFromAlbum",
        Command::UndoAlbumChange(_) => "undoAlbumChange",
        Command::MergeDuplicates(_) => "mergeDuplicates",
        Command::SetStackKey(_) => "setStackKey",
        Command::RenamePerson(_) => "renamePerson",
        Command::SetPersonHidden(_) => "setPersonHidden",
        Command::SetPersonCover(_) => "setPersonCover",
        Command::MergePeople(_) => "mergePeople",
        Command::CreatePerson(_) => "createPerson",
        Command::AssignFaces(_) => "assignFaces",
        Command::RejectFaces(_) => "rejectFaces",
        Command::KeepPeopleApart(_) => "keepPeopleApart",
        Command::AddFace(_) => "addFace",
        Command::MoveFace(_) => "moveFace",
        Command::DismissFace(_) => "dismissFace",
        Command::UndoPeopleEdit(_) => "undoPeopleEdit",
        Command::SetCaptureTime(_) => "setCaptureTime",
        Command::ShiftCaptureTime(_) => "shiftCaptureTime",
        Command::SetCaptureOffset(_) => "setCaptureOffset",
        Command::ResetCaptureTime(_) => "resetCaptureTime",
        Command::SetLocation(_) => "setLocation",
        Command::RemoveLocation(_) => "removeLocation",
        Command::ResetLocation(_) => "resetLocation",
        Command::UndoCorrection(_) => "undoCorrection",
        Command::SetPhotoEdit(_) => "setPhotoEdit",
        Command::TurnPhotos(_) => "turnPhotos",
        Command::AdjustPhotos(_) => "adjustPhotos",
        Command::ResetPhotoEdit(_) => "resetPhotoEdit",
        Command::UndoPhotoEdit(_) => "undoPhotoEdit",
        Command::KeepPhotoVersion(_) => "keepPhotoVersion",
        Command::RenamePhotoVersion(_) => "renamePhotoVersion",
        Command::DropPhotoVersion(_) => "dropPhotoVersion",
        Command::SetVideoTrim(_) => "setVideoTrim",
        Command::ResetVideoTrim(_) => "resetVideoTrim",
        Command::UndoVideoTrim(_) => "undoVideoTrim",
        Command::Pin(_) => "pin",
        Command::Unpin(_) => "unpin",
        Command::MovePin(_) => "movePin",
        Command::RenameTrip(_) => "renameTrip",
        Command::SetTripHidden(_) => "setTripHidden",
    }
}

/// Checks the command's fields and brings them into the form that is applied: repeated ids once, a caption trimmed.
#[expect(clippy::too_many_lines, reason = "one arm per command")]
fn normalize(command: Command) -> Result<Command, Error> {
    Ok(match command {
        Command::SetFavourite(FavouriteChange { asset_ids, favourite }) => {
            Command::SetFavourite(FavouriteChange { asset_ids: asset_ids_of(asset_ids)?, favourite })
        }
        Command::SetArchived(ArchiveChange { asset_ids, archived }) => {
            Command::SetArchived(ArchiveChange { asset_ids: asset_ids_of(asset_ids)?, archived })
        }
        Command::SetCaption(CaptionChange { asset_id, caption }) => {
            Command::SetCaption(CaptionChange { asset_id, caption: caption_of(caption.as_deref())? })
        }
        Command::SetRating(RatingChange { asset_ids, rating }) => {
            if rating.is_some_and(|stars| !(1..=5).contains(&stars)) {
                return Err(Error::bad_request("invalid_rating", "a rating is 1 to 5 stars"));
            }
            Command::SetRating(RatingChange { asset_ids: asset_ids_of(asset_ids)?, rating })
        }
        Command::ChangeKeywords(KeywordChange { asset_ids, add, remove }) => {
            let count = |keywords: &[String]| keywords.len() <= MAX_KEYWORDS;
            if (add.is_empty() && remove.is_empty()) || !count(&add) || !count(&remove) {
                return Err(Error::invalid_request(
                    "add and remove hold at most 100 keywords each and one of them any",
                ));
            }
            for keyword in add.iter().chain(&remove) {
                keyword_of(keyword)?;
            }
            Command::ChangeKeywords(KeywordChange { asset_ids: asset_ids_of(asset_ids)?, add, remove })
        }
        Command::SetDisplay(DisplayChange { asset_ids, display }) => {
            Command::SetDisplay(DisplayChange { asset_ids: asset_ids_of(asset_ids)?, display })
        }
        Command::SetContent(change) => {
            Command::SetContent(ContentChange { asset_ids: asset_ids_of(change.asset_ids)?, ..change })
        }
        Command::Trash(AssetSelection { asset_ids }) => {
            Command::Trash(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::Restore(AssetSelection { asset_ids }) => {
            Command::Restore(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::DeletePermanently(AssetSelection { asset_ids }) => {
            Command::DeletePermanently(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::Hide(AssetSelection { asset_ids }) => {
            Command::Hide(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::CreateAlbum(AlbumName { album_id, name }) => {
            check_new_album(album_id)?;
            Command::CreateAlbum(AlbumName { album_id, name: validate::display_name(&name, "invalid_album_name")? })
        }
        Command::CreateSmartAlbum(mut album) => {
            check_new_album(album.album_id)?;
            album.name = validate::display_name(&album.name, "invalid_album_name")?;
            album.rule = album_rule(album.rule)?;
            Command::CreateSmartAlbum(album)
        }
        Command::SetAlbumRule(mut change) => {
            change.rule = album_rule(change.rule)?;
            Command::SetAlbumRule(change)
        }
        Command::RenameAlbum(AlbumName { album_id, name }) => {
            Command::RenameAlbum(AlbumName { album_id, name: validate::display_name(&name, "invalid_album_name")? })
        }
        Command::DeleteAlbum(selection) => Command::DeleteAlbum(selection),
        Command::AddToAlbum(AlbumAssets { album_id, asset_ids }) => {
            Command::AddToAlbum(AlbumAssets { album_id, asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::RemoveFromAlbum(AlbumAssets { album_id, asset_ids }) => {
            Command::RemoveFromAlbum(AlbumAssets { album_id, asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::MergeDuplicates(merge) => {
            Command::MergeDuplicates(DuplicateMerge { asset_ids: asset_ids_of(merge.asset_ids)?, ..merge })
        }
        Command::SetCaptureTime(change) => Command::SetCaptureTime(CaptureTimeChange {
            asset_ids: asset_ids_of(change.asset_ids)?,
            offset_seconds: change.offset_seconds.map(offset_of).transpose()?,
            ..change
        }),
        Command::ShiftCaptureTime(CaptureTimeShift { asset_ids, seconds }) => {
            Command::ShiftCaptureTime(CaptureTimeShift { asset_ids: asset_ids_of(asset_ids)?, seconds })
        }
        Command::SetCaptureOffset(CaptureOffsetChange { asset_ids, offset_seconds }) => {
            Command::SetCaptureOffset(CaptureOffsetChange {
                asset_ids: asset_ids_of(asset_ids)?,
                offset_seconds: offset_of(offset_seconds)?,
            })
        }
        Command::ResetCaptureTime(AssetSelection { asset_ids }) => {
            Command::ResetCaptureTime(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::SetLocation(LocationChange { asset_ids, latitude, longitude }) => {
            if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
                return Err(Error::bad_request(
                    "invalid_location",
                    "a latitude is from -90 to 90 degrees and a longitude from -180 to 180",
                ));
            }
            Command::SetLocation(LocationChange { asset_ids: asset_ids_of(asset_ids)?, latitude, longitude })
        }
        Command::RemoveLocation(AssetSelection { asset_ids }) => {
            Command::RemoveLocation(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::ResetLocation(AssetSelection { asset_ids }) => {
            Command::ResetLocation(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::TurnPhotos(PhotoTurn { asset_ids, quarter_turns }) => {
            if !(1..=3).contains(&quarter_turns) {
                return Err(Error::bad_request("invalid_edit", "photos are turned by 1 to 3 quarters"));
            }
            Command::TurnPhotos(PhotoTurn { asset_ids: asset_ids_of(asset_ids)?, quarter_turns })
        }
        Command::AdjustPhotos(mut change) => {
            if !change.adjustments.is_valid() || !(0.0..=100.0).contains(&change.strength) {
                return Err(Error::bad_request("invalid_edit", "a setting is out of range"));
            }
            if change.exact && change.mode == AdjustmentMode::Style && change.adjustments.is_neutral() {
                return Err(Error::bad_request("invalid_edit", "a style that sets nothing can only be fitted"));
            }
            if let Some(style) = &change.style
                && (change.mode != AdjustmentMode::Replace
                    || !style.is_valid(&change.adjustments.clone().at_strength(change.strength)))
            {
                return Err(Error::bad_request("invalid_edit", "the style is not in the settings"));
            }
            if change.raw.is_some_and(|process| {
                process > RAW_PROCESS || (process != 0 && change.mode != AdjustmentMode::Replace)
            }) {
                return Err(Error::bad_request("invalid_edit", "only settings of a photo start from its sensor data"));
            }
            change.asset_ids = asset_ids_of(change.asset_ids)?;
            change.name = preset_name_of(change.name.as_deref())?;
            Command::AdjustPhotos(change)
        }
        Command::SetPhotoEdit(mut change) => {
            let is_edit = |step: &EditStep| {
                (step.edit.clone().tidied(), &step.style) == (change.edit.clone().tidied(), &change.style)
            };
            if change.steps.len() > MAX_STEPS || !change.steps.last().is_none_or(is_edit) {
                return Err(Error::invalid_request("steps holds at most 200 steps, the last of them the edit"));
            }
            for step in &mut change.steps {
                step.name = preset_name_of(step.name.as_deref())?;
            }
            for style in change.steps.iter_mut().map(|step| &mut step.style).chain([&mut change.style]).flatten() {
                style.name = preset_name_of(style.name.as_deref())?;
            }
            Command::SetPhotoEdit(change)
        }
        Command::ResetPhotoEdit(AssetSelection { asset_ids }) => {
            Command::ResetPhotoEdit(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::KeepPhotoVersion(mut change) => {
            change.name = validate::version_name(&change.name)?;
            Command::KeepPhotoVersion(change)
        }
        Command::RenamePhotoVersion(PhotoVersionRename { asset_id, from, to }) => {
            Command::RenamePhotoVersion(PhotoVersionRename { asset_id, from, to: validate::version_name(&to)? })
        }
        Command::ResetVideoTrim(AssetSelection { asset_ids }) => {
            Command::ResetVideoTrim(AssetSelection { asset_ids: asset_ids_of(asset_ids)? })
        }
        Command::RenamePerson(PersonName { person_id, name }) => {
            Command::RenamePerson(PersonName { person_id, name: person_name_of(name.as_deref())? })
        }
        Command::RenameTrip(TripName { trip_id, name }) => {
            let name = name.map(|name| validate::display_name(&name, "invalid_trip_name")).transpose()?;
            Command::RenameTrip(TripName { trip_id, name })
        }
        Command::MergePeople(PeopleMerge { person_id, other_ids }) => {
            let other_ids = each_once(other_ids);
            if other_ids.is_empty() || other_ids.len() > MAX_MERGED || other_ids.contains(&person_id) {
                return Err(Error::invalid_request("otherIds holds 1 to 100 other people"));
            }
            Command::MergePeople(PeopleMerge { person_id, other_ids })
        }
        Command::CreatePerson(PersonCreate { person_id, faces, name }) => {
            if person_id.get_version_num() != 7 {
                return Err(Error::invalid_request("a person id is a UUIDv7"));
            }
            let name = person_name_of(name.as_deref())?;
            Command::CreatePerson(PersonCreate { person_id, faces: faces_of(faces)?, name })
        }
        Command::AssignFaces(FacesOfPerson { person_id, faces }) => {
            Command::AssignFaces(FacesOfPerson { person_id, faces: faces_of(faces)? })
        }
        Command::RejectFaces(FacesOfPerson { person_id, faces }) => {
            Command::RejectFaces(FacesOfPerson { person_id, faces: faces_of(faces)? })
        }
        Command::KeepPeopleApart(PeoplePair { person_id, other_id }) if person_id == other_id => {
            return Err(Error::invalid_request("personId and otherId are the same person"));
        }
        Command::AddFace(FaceAddition { face_id, asset_id, place, geometry_id }) => {
            if face_id.get_version_num() != 7 {
                return Err(Error::invalid_request("a face id is a UUIDv7"));
            }
            Command::AddFace(FaceAddition { face_id, asset_id, place: place_of(place)?, geometry_id })
        }
        Command::MoveFace(FaceMove { face_id, place, geometry_id }) => {
            Command::MoveFace(FaceMove { face_id, place: place_of(place)?, geometry_id })
        }
        unchecked @ (Command::SetAlbumCover(_)
        | Command::UndoHide(_)
        | Command::UndoAlbumChange(_)
        | Command::SetStackKey(_)
        | Command::SetPersonHidden(_)
        | Command::SetPersonCover(_)
        | Command::KeepPeopleApart(_)
        | Command::DismissFace(_)
        | Command::UndoPeopleEdit(_)
        | Command::UndoCorrection(_)
        | Command::UndoPhotoEdit(_)
        | Command::DropPhotoVersion(_)
        | Command::SetVideoTrim(_)
        | Command::UndoVideoTrim(_)
        | Command::Pin(_)
        | Command::Unpin(_)
        | Command::MovePin(_)
        | Command::SetTripHidden(_)) => unchecked,
    })
}

fn check_new_album(id: Uuid) -> Result<(), Error> {
    if id.get_version_num() == 7 { Ok(()) } else { Err(Error::invalid_request("an album id is a UUIDv7")) }
}

fn person_name_of(name: Option<&str>) -> Result<Option<String>, Error> {
    name.map(|name| validate::display_name(name, "invalid_person_name")).transpose()
}

fn preset_name_of(name: Option<&str>) -> Result<Option<String>, Error> {
    name.map(|name| validate::display_name(name, "invalid_preset_name")).transpose()
}

fn faces_of(faces: FaceSelection) -> Result<FaceSelection, Error> {
    Ok(match faces {
        FaceSelection::Ids(FaceIds { face_ids }) => {
            let face_ids = each_once(face_ids);
            if face_ids.is_empty() || face_ids.len() > MAX_ASSETS {
                return Err(Error::invalid_request("faceIds holds 1 to 1000 faces"));
            }
            FaceSelection::Ids(FaceIds { face_ids })
        }
        FaceSelection::Photos(PersonPhotos { person_id, asset_ids }) => {
            FaceSelection::Photos(PersonPhotos { person_id, asset_ids: asset_ids_of(asset_ids)? })
        }
    })
}

/// The place within the picture, without what rounding added.
fn place_of(FacePlace { left, top, width, height }: FacePlace) -> Result<FacePlace, Error> {
    let inside = |start: f64, length: f64| {
        (-ROUNDING..=1.0).contains(&start) && length >= MIN_FACE_SIDE && start + length <= 1.0 + ROUNDING
    };
    if !inside(left, width) || !inside(top, height) {
        return Err(Error::bad_request(
            "invalid_face_place",
            "a face lies within the picture, and each side is at least 0.005 of the picture's",
        ));
    }
    let (left, top) = (left.max(0.0), top.max(0.0));
    Ok(FacePlace { left, top, width: width.min(1.0 - left), height: height.min(1.0 - top) })
}

/// The ids, each once, in the order first given.
fn each_once(mut ids: Vec<Uuid>) -> Vec<Uuid> {
    let mut seen = HashSet::new();
    ids.retain(|id| seen.insert(*id));
    ids
}

/// 1 to [`MAX_ASSETS`] ids, each once, in the order first given.
pub(super) fn asset_ids_of(ids: Vec<Uuid>) -> Result<Vec<Uuid>, Error> {
    let ids = each_once(ids);
    if ids.is_empty() || ids.len() > MAX_ASSETS {
        return Err(Error::invalid_request("assetIds holds 1 to 1000 assets"));
    }
    Ok(ids)
}

fn offset_of(seconds: i32) -> Result<i32, Error> {
    if (-MAX_OFFSET..=MAX_OFFSET).contains(&seconds) {
        Ok(seconds)
    } else {
        Err(Error::bad_request("invalid_capture_offset", "a UTC offset is at most 14 hours either way"))
    }
}

/// Trimmed, without control characters but line breaks and tabs; empty is no caption.
fn caption_of(caption: Option<&str>) -> Result<Option<String>, Error> {
    let caption = caption.map(str::trim).filter(|caption| !caption.is_empty());
    let Some(caption) = caption else {
        return Ok(None);
    };
    if caption.chars().count() > captions::MAX || caption.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(Error::bad_request(
            "invalid_caption",
            "a caption has at most 2000 characters and no control characters but line breaks and tabs",
        ));
    }
    Ok(Some(caption.to_owned()))
}

/// A keyword as it is stored and compared.
pub(super) fn keyword_of(text: &str) -> Result<Keyword, Error> {
    Keyword::new(text).ok_or_else(|| {
        Error::bad_request("invalid_keyword", "a keyword has 1 to 100 characters and no control characters")
    })
}

/// What came of a command.
#[derive(Debug, Default)]
struct Done {
    /// Whether it queued jobs.
    queued: bool,
    version_refused: Option<VersionRefusal>,
}

impl Done {
    const QUEUED: Self = Self { queued: true, version_refused: None };
}

/// Applies a normalized command for `user`, sent under `id`.
#[expect(clippy::too_many_lines, reason = "one arm per command")]
fn execute(
    tx: &Transaction<'_>,
    user: Uuid,
    id: Uuid,
    command: &Command,
    fitted: &HashMap<Uuid, Fitted>,
    now: i64,
) -> Result<Done, Error> {
    let by = Author { user, command: id, now };
    match command {
        Command::SetFavourite(FavouriteChange { asset_ids, favourite }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::assets::set_favourite(tx, asset_ids, *favourite)?;
        }
        Command::SetArchived(ArchiveChange { asset_ids, archived }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::assets::set_archived(tx, asset_ids, *archived)?;
        }
        Command::SetCaption(CaptionChange { asset_id, caption }) => {
            db::assets::check_editable(tx, user, &[*asset_id])?;
            db::assets::set_caption(tx, *asset_id, caption.as_deref())?;
        }
        Command::SetRating(RatingChange { asset_ids, rating }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::labels::rate(tx, asset_ids, *rating)?;
        }
        Command::ChangeKeywords(KeywordChange { asset_ids, add, remove }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            let keywords = |texts: &[String]| texts.iter().map(|text| keyword_of(text)).collect::<Result<Vec<_>, _>>();
            db::labels::change_keywords(tx, asset_ids, &keywords(add)?, &keywords(remove)?)?;
        }
        Command::SetDisplay(DisplayChange { asset_ids, display }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            if *display == AssetDisplay::Raw {
                let mut without = Vec::new();
                for &asset in asset_ids {
                    if !db::assets::has_raw(tx, asset)? {
                        without.push(asset);
                    }
                }
                if !without.is_empty() {
                    return Err(Error::Assets {
                        status: StatusCode::CONFLICT,
                        code: "no_raw",
                        message: "some assets have no RAW to show",
                        asset_ids: without,
                    });
                }
            }
            let changed = db::assets::set_display(tx, asset_ids, *display)?;
            for &asset in &changed {
                jobs::enqueue_derived(tx, asset, Priority::Upload)?;
            }
            return Ok(Done { queued: !changed.is_empty(), ..Done::default() });
        }
        Command::SetContent(ContentChange { asset_ids, content, belongs }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::edits::check_photos(tx, asset_ids)?;
            db::contents::choose(tx, asset_ids, *content, *belongs)?;
        }
        Command::Trash(AssetSelection { asset_ids }) => db::trash::trash(tx, user, asset_ids, now)?,
        Command::Restore(AssetSelection { asset_ids }) => {
            db::trash::restore(tx, user, asset_ids, now)?;
            for job in &AFTER_RESTORING {
                jobs::enqueue(tx, job, Priority::Backlog)?;
            }
            return Ok(Done::QUEUED);
        }
        Command::DeletePermanently(AssetSelection { asset_ids }) => {
            db::trash::delete_permanently(tx, user, asset_ids, now)?;
            jobs::enqueue(tx, &Job::RemoveFiles, Priority::Backlog)?;
            return Ok(Done::QUEUED);
        }
        Command::Hide(AssetSelection { asset_ids }) => db::hidden::hide(tx, user, id, asset_ids, now)?,
        Command::UndoHide(HidingUndo { command_id }) => db::hidden::undo(tx, user, *command_id, now)?,
        Command::CreateAlbum(AlbumName { album_id, name }) => db::albums::create(tx, user, *album_id, name, now)?,
        Command::CreateSmartAlbum(album) => {
            let SmartAlbum { album_id, name, rule } = album.as_ref();
            db::album_rules::check(tx, user, rule)?;
            db::albums::create(tx, user, *album_id, name, now)?;
            db::album_rules::set(tx, *album_id, rule)?;
        }
        Command::SetAlbumRule(change) => {
            let AlbumRuleChange { album_id, rule, accepts_future_photos } = change.as_ref();
            db::album_access::check_owner(tx, user, *album_id)?;
            db::album_rules::check(tx, user, rule)?;
            db::album_rules::replace(tx, *album_id, rule, *accepts_future_photos)?;
        }
        Command::RenameAlbum(AlbumName { album_id, name }) => {
            db::album_access::check_owner(tx, user, *album_id)?;
            db::albums::rename(tx, *album_id, name)?;
        }
        Command::SetAlbumCover(AlbumCover { album_id, asset_id }) => {
            db::album_access::check_owner(tx, user, *album_id)?;
            if let Some(asset) = *asset_id
                && !db::album_access::shows(tx, user, *album_id, asset)?
            {
                return Err(Error::not_found("asset_not_in_album"));
            }
            db::albums::set_cover(tx, *album_id, *asset_id)?;
        }
        Command::DeleteAlbum(AlbumSelection { album_id }) => {
            db::album_access::check_owner(tx, user, *album_id)?;
            db::albums::delete(tx, *album_id, now)?;
        }
        Command::AddToAlbum(AlbumAssets { album_id, asset_ids }) => {
            db::album_access::check_contributor(tx, user, *album_id)?;
            db::album_rules::check_by_hand(tx, *album_id)?;
            db::assets::check_editable(tx, user, asset_ids)?;
            db::albums::add(tx, user, Some(id), *album_id, asset_ids, now)?;
        }
        Command::RemoveFromAlbum(AlbumAssets { album_id, asset_ids }) => {
            db::album_access::role(tx, user, *album_id)?;
            db::album_rules::check_by_hand(tx, *album_id)?;
            db::albums::remove(tx, user, id, *album_id, asset_ids, now)?;
        }
        Command::UndoAlbumChange(AlbumChangeUndo { command_id }) => db::albums::undo(tx, user, *command_id, now)?,
        Command::MergeDuplicates(merge) => {
            let taken = db::duplicates::merge(tx, &by, merge)?;
            if let Some(asset) = taken.pictures {
                jobs::enqueue(tx, &Job::Derive(Derive { asset }), Priority::Upload)?;
            }
            draw_edits(tx, &by, taken.edit)?;
            cut_videos(tx, taken.trim)?;
            // A location the kept asset took over gives it a place.
            return find_places(tx);
        }
        Command::SetStackKey(StackKeyChange { asset_id }) => {
            db::assets::check_editable(tx, user, &[*asset_id])?;
            if !db::stacks::set_key(tx, *asset_id)? {
                return Err(Error::conflict("asset_not_stacked", "the asset is in no stack"));
            }
        }
        Command::RenamePerson(_)
        | Command::SetPersonHidden(_)
        | Command::SetPersonCover(_)
        | Command::MergePeople(_)
        | Command::CreatePerson(_)
        | Command::AssignFaces(_)
        | Command::RejectFaces(_)
        | Command::KeepPeopleApart(_) => {
            execute_people(tx, user, id, command, now)?;
            // Who a face is tells who others may be.
            jobs::enqueue(tx, &Job::GroupFaces, Priority::Upload)?;
            return Ok(Done::QUEUED);
        }
        Command::AddFace(_) | Command::MoveFace(_) | Command::DismissFace(_) | Command::UndoPeopleEdit(_) => {
            execute_people(tx, user, id, command, now)?;
            jobs::enqueue(tx, &Job::GroupFaces, Priority::Upload)?;
            // A photo whose frames changed is looked at again.
            jobs::enqueue(tx, &Job::FindFaces, Priority::Upload)?;
            return Ok(Done::QUEUED);
        }
        Command::SetCaptureTime(CaptureTimeChange { asset_ids, local, offset_seconds }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            let moment = Moment {
                local: local.assume_utc().unix_timestamp(),
                nanos: local.nanosecond(),
                offset: *offset_seconds,
            };
            db::corrections::set_capture(tx, id, asset_ids, moment, now)?;
        }
        Command::ShiftCaptureTime(CaptureTimeShift { asset_ids, seconds }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::corrections::shift_capture(tx, id, asset_ids, *seconds, now)?;
        }
        Command::SetCaptureOffset(CaptureOffsetChange { asset_ids, offset_seconds }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::corrections::set_offset(tx, id, asset_ids, *offset_seconds)?;
        }
        Command::ResetCaptureTime(AssetSelection { asset_ids }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::corrections::reset_capture(tx, id, asset_ids)?;
        }
        Command::SetLocation(LocationChange { asset_ids, latitude, longitude }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::corrections::set_location(tx, id, asset_ids, Some((*latitude, *longitude)))?;
            return find_places(tx);
        }
        Command::RemoveLocation(AssetSelection { asset_ids }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::corrections::set_location(tx, id, asset_ids, None)?;
            return find_places(tx);
        }
        Command::ResetLocation(AssetSelection { asset_ids }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            db::corrections::reset_location(tx, id, asset_ids)?;
            return find_places(tx);
        }
        Command::UndoCorrection(CorrectionUndo { command_id }) => {
            if db::corrections::undo(tx, user, *command_id)? == Field::Location {
                return find_places(tx);
            }
        }
        Command::SetPhotoEdit(change) => {
            let PhotoEditChange { asset_id, edit, style, steps, keep } = change.as_ref();
            db::assets::check_editable(tx, user, &[*asset_id])?;
            let edit = Shown { settings: edit.clone(), style: style.clone() };
            let saved = db::edits::set(tx, &by, *asset_id, edit, steps, keep.as_ref())?;
            let done = draw_edits(tx, &by, saved.changed.then_some(*asset_id))?;
            return Ok(Done { version_refused: saved.refused, ..done });
        }
        Command::AdjustPhotos(change) => {
            db::assets::check_editable(tx, user, &change.asset_ids)?;
            return draw_edits(tx, &by, db::edits::adjust(tx, &by, change, fitted)?);
        }
        Command::TurnPhotos(PhotoTurn { asset_ids, quarter_turns }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            return draw_edits(tx, &by, db::edits::turn(tx, &by, asset_ids, *quarter_turns)?);
        }
        Command::ResetPhotoEdit(AssetSelection { asset_ids }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            return draw_edits(tx, &by, db::edits::reset(tx, &by, asset_ids)?);
        }
        Command::UndoPhotoEdit(PhotoEditUndo { command_id }) => {
            return draw_edits(tx, &by, db::edits::undo(tx, &by, *command_id)?);
        }
        Command::KeepPhotoVersion(change) => {
            let PhotoVersionKeep { asset_id, name, edit, style } = change.as_ref();
            db::assets::check_editable(tx, user, &[*asset_id])?;
            let state = Shown { settings: edit.clone(), style: style.clone() };
            db::edits::versions::keep(tx, &by, *asset_id, name, state)?;
        }
        Command::RenamePhotoVersion(PhotoVersionRename { asset_id, from, to }) => {
            db::assets::check_editable(tx, user, &[*asset_id])?;
            db::edits::versions::rename(tx, &by, *asset_id, from, to)?;
        }
        Command::DropPhotoVersion(PhotoVersionDrop { asset_id, name }) => {
            db::assets::check_editable(tx, user, &[*asset_id])?;
            db::edits::versions::drop(tx, &by, *asset_id, name)?;
        }
        Command::SetVideoTrim(VideoTrimChange { asset_id, trim }) => {
            db::assets::check_editable(tx, user, &[*asset_id])?;
            let changed = db::trims::set(tx, &by, *asset_id, *trim)?;
            return cut_videos(tx, changed.then_some(*asset_id));
        }
        Command::ResetVideoTrim(AssetSelection { asset_ids }) => {
            db::assets::check_editable(tx, user, asset_ids)?;
            return cut_videos(tx, db::trims::reset(tx, &by, asset_ids)?);
        }
        Command::UndoVideoTrim(VideoTrimUndo { command_id }) => {
            return cut_videos(tx, db::trims::undo(tx, &by, *command_id)?);
        }
        Command::Pin(PinSelection { pin }) => db::pins::add(tx, user, *pin)?,
        Command::Unpin(PinSelection { pin }) => db::pins::remove(tx, user, *pin)?,
        Command::MovePin(PinMove { pin, before }) => db::pins::reorder(tx, user, *pin, *before)?,
        Command::RenameTrip(TripName { trip_id, name }) => db::trips::rename(tx, user, *trip_id, name.as_deref())?,
        Command::SetTripHidden(TripHiding { trip_id, hidden }) => db::trips::set_hidden(tx, user, *trip_id, *hidden)?,
    }
    Ok(Done::default())
}

/// Queues the drawing of the photos whose edits changed.
fn draw_edits(tx: &Transaction<'_>, by: &Author, assets: impl IntoIterator<Item = Uuid>) -> Result<Done, Error> {
    let mut queued = false;
    for asset in assets {
        if db::raws::edited(tx, asset, by.command)? {
            jobs::enqueue(tx, &Job::Derive(Derive { asset }), Priority::Upload)?;
        }
        jobs::enqueue(tx, &Job::DrawEdit(DrawEdit { asset }), Priority::Edit)?;
        queued = true;
    }
    Ok(Done { queued, ..Done::default() })
}

/// Queues the cutting of the videos whose trims changed.
fn cut_videos(tx: &Transaction<'_>, assets: impl IntoIterator<Item = Uuid>) -> Result<Done, Error> {
    let mut queued = false;
    for asset in assets {
        jobs::enqueue(tx, &Job::CutVideo(CutVideo { asset }), Priority::Edit)?;
        queued = true;
    }
    Ok(Done { queued, ..Done::default() })
}

fn find_places(tx: &Transaction<'_>) -> Result<Done, Error> {
    jobs::enqueue(tx, &Job::FindPlaces, Priority::Upload)?;
    Ok(Done::QUEUED)
}

fn execute_people(tx: &Transaction<'_>, user: Uuid, id: Uuid, command: &Command, now: i64) -> Result<(), Error> {
    match command {
        Command::RenamePerson(PersonName { person_id, name }) => {
            db::people::library_of(tx, user, *person_id)?;
            db::people::rename(tx, *person_id, name.as_deref(), now)?;
        }
        Command::SetPersonHidden(PersonHiding { person_id, hidden }) => {
            db::people::library_of(tx, user, *person_id)?;
            db::people::set_hidden(tx, *person_id, *hidden)?;
        }
        Command::SetPersonCover(PersonCover { person_id, face_id }) => {
            db::people::library_of(tx, user, *person_id)?;
            db::people::set_cover(tx, user, *person_id, *face_id, now)?;
        }
        Command::MergePeople(PeopleMerge { person_id, other_ids }) => {
            db::people::merge(tx, user, id, *person_id, other_ids, now)?;
        }
        Command::CreatePerson(PersonCreate { person_id, faces, name }) => {
            db::people::create(tx, user, id, *person_id, faces, name.as_deref(), now)?;
        }
        Command::AssignFaces(FacesOfPerson { person_id, faces }) => {
            db::people::assign(tx, user, id, faces, *person_id, now)?;
        }
        Command::RejectFaces(FacesOfPerson { person_id, faces }) => {
            db::people::reject(tx, user, id, faces, *person_id, now)?;
        }
        Command::KeepPeopleApart(PeoplePair { person_id, other_id }) => {
            db::people::keep_apart(tx, user, id, *person_id, *other_id, now)?;
        }
        Command::AddFace(FaceAddition { face_id, asset_id, place, geometry_id }) => {
            db::people::add(tx, user, id, *face_id, *asset_id, frame_of(*place, *geometry_id), now)?;
        }
        Command::MoveFace(FaceMove { face_id, place, geometry_id }) => {
            db::people::move_to(tx, user, id, *face_id, frame_of(*place, *geometry_id), now)?;
        }
        Command::DismissFace(FaceDismissal { face_id }) => db::people::dismiss(tx, user, id, *face_id, now)?,
        Command::UndoPeopleEdit(PeopleEdit { command_id }) => db::people::undo(tx, user, *command_id, now)?,
        _ => return Err(Error::internal("not a command about people")),
    }
    Ok(())
}

fn frame_of(FacePlace { left, top, width, height }: FacePlace, geometry: Option<Uuid>) -> Frame {
    Frame { place: CropArea { left, top, width, height }, geometry }
}

#[cfg(test)]
mod content_tests;

#[cfg(test)]
mod correction_tests;

#[cfg(test)]
pub(super) mod edit_tests;

#[cfg(test)]
pub(super) mod trim_tests;

#[cfg(test)]
mod hiding_tests;

#[cfg(test)]
mod eye_tests;

#[cfg(test)]
mod label_tests;

#[cfg(test)]
pub(super) mod mask_tests;

#[cfg(test)]
pub(super) mod subject_tests;

#[cfg(test)]
pub(super) mod retouch_tests;

#[cfg(test)]
mod process_tests;

#[cfg(test)]
mod raw_tests;

#[cfg(test)]
mod sensor_tests;

#[cfg(test)]
mod sidecar_tests;

#[cfg(test)]
mod style_tests;

#[cfg(test)]
mod version_tests;

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::{Method, StatusCode};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use crate::api::assets::tests::{asset, move_to};
    use crate::api::libraries::tests::shared_with;
    use crate::testing::{Session, TestApp, TestResponse, request};

    pub(crate) async fn command_with(app: &TestApp, session: &Session, id: Uuid, command: &Value) -> TestResponse {
        let body = json!({ "id": id, "command": command });
        app.send(request(Method::POST, "/api/commands").session(session).json(&body)).await
    }

    /// Sends `command` under a new id and expects it to be applied.
    pub(crate) async fn command(app: &TestApp, session: &Session, command: &Value) -> TestResponse {
        command_with(app, session, Uuid::now_v7(), command).await
    }

    pub(crate) async fn shown(app: &TestApp, session: &Session, asset: Uuid) -> Value {
        let response = app.send(request(Method::GET, &format!("/api/assets/{asset}")).session(session).empty()).await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        response.json()
    }

    fn refused(response: &TestResponse) -> (StatusCode, String, Value) {
        (response.status, response.error(), response.json()["assetIds"].clone())
    }

    #[tokio::test]
    async fn favourites_and_captions_of_a_shared_asset_are_the_same_for_every_member() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (first, second) = (asset(&app, &anna).await, asset(&app, &anna).await);
        move_to(&app, &anna, &[first, second], "shared").await;
        let changes = app.state().changes();
        let before = *changes.borrow();

        let favoured = command(
            &app,
            &ben,
            &json!({ "type": "setFavourite", "assetIds": [first, second, first], "favourite": true }),
        )
        .await;
        let seqs = "SELECT count(DISTINCT seq) FROM assets WHERE favourite = 1";
        assert_eq!(app.query_i64(seqs, []).await, 1, "one command changes its assets at one sequence number");
        let archived =
            command(&app, &ben, &json!({ "type": "setArchived", "assetIds": [second], "archived": true })).await;
        let captioned =
            command(&app, &ben, &json!({ "type": "setCaption", "assetId": first, "caption": "  At the lake\n " }))
                .await;

        for response in [&favoured, &archived, &captioned] {
            assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        }
        let first_shown = shown(&app, &anna, first).await;
        let second_shown = shown(&app, &anna, second).await;
        assert_eq!((&first_shown["favourite"], &first_shown["archived"]), (&json!(true), &json!(false)));
        assert_eq!((&second_shown["favourite"], &second_shown["archived"]), (&json!(true), &json!(true)));
        assert_eq!(first_shown["caption"], "At the lake");
        assert!(*changes.borrow() > before, "the change is announced");
    }

    #[tokio::test]
    async fn the_last_writer_wins_and_an_empty_caption_removes_it() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;

        command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": "First" })).await;
        command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": "Second" })).await;
        assert_eq!(shown(&app, &anna, id).await["caption"], "Second");

        let seq = app.query_i64("SELECT seq FROM assets", []).await;
        command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": "Second" })).await;
        assert_eq!(
            app.query_i64("SELECT seq FROM assets", []).await,
            seq,
            "an unchanged field leaves the asset as it is"
        );

        command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": " \n " })).await;
        assert_eq!(shown(&app, &anna, id).await["caption"], Value::Null);
        command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": "Third" })).await;
        command(&app, &anna, &json!({ "type": "setCaption", "assetId": id })).await;
        assert_eq!(shown(&app, &anna, id).await["caption"], Value::Null);
    }

    #[tokio::test]
    async fn a_caption_written_by_hand_may_be_what_cameras_write() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;

        command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": "OLYMPUS DIGITAL CAMERA" }))
            .await;

        assert_eq!(shown(&app, &anna, id).await["caption"], "OLYMPUS DIGITAL CAMERA");
    }

    #[tokio::test]
    async fn a_retried_command_is_applied_once_and_answers_as_before() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = asset(&app, &anna).await;
        let id = Uuid::now_v7();
        let favour = json!({ "type": "setFavourite", "assetIds": [asset], "favourite": true });

        let first = command_with(&app, &anna, id, &favour).await;
        command(&app, &anna, &json!({ "type": "setFavourite", "assetIds": [asset], "favourite": false })).await;
        let seq = app.query_i64("SELECT value FROM sequence", []).await;
        let retried = command_with(&app, &anna, id, &favour).await;

        assert_eq!(first.status, StatusCode::OK);
        assert_eq!((retried.status, retried.json()), (StatusCode::OK, first.json()));
        assert_eq!(first.json()["id"], json!(id));
        assert_eq!(shown(&app, &anna, asset).await["favourite"], false, "the retry changed nothing");
        assert_eq!(app.query_i64("SELECT value FROM sequence", []).await, seq);
        assert_eq!(app.query_i64("SELECT count(*) FROM commands", []).await, 2);
    }

    #[tokio::test]
    async fn a_command_applied_before_results_had_a_sequence_number_answers_without_one() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let asset = asset(&app, &anna).await;
        let id = Uuid::now_v7();
        let favour = json!({ "type": "setFavourite", "assetIds": [asset], "favourite": true });
        let first = command_with(&app, &anna, id, &favour).await.json();
        assert_eq!(first["seq"], app.query_i64("SELECT value FROM sequence", []).await);
        app.sql("UPDATE commands SET result = json_remove(result, '$.seq')", []).await;

        let retried = command_with(&app, &anna, id, &favour).await;

        assert_eq!(retried.status, StatusCode::OK, "{:?}", retried.body);
        assert_eq!(retried.json(), json!({ "id": id, "appliedAt": first["appliedAt"], "seq": null }));
    }

    #[tokio::test]
    async fn the_same_id_with_another_command_or_from_another_user_conflicts() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let asset = asset(&app, &anna).await;
        move_to(&app, &anna, &[asset], "shared").await;
        let id = Uuid::now_v7();
        let favour = json!({ "type": "setFavourite", "assetIds": [asset], "favourite": true });
        command_with(&app, &anna, id, &favour).await;

        let other =
            command_with(&app, &anna, id, &json!({ "type": "setFavourite", "assetIds": [asset], "favourite": false }))
                .await;
        let reordered =
            command_with(&app, &anna, id, &json!({ "type": "setArchived", "assetIds": [asset], "archived": true }))
                .await;
        let stranger = command_with(&app, &ben, id, &favour).await;

        for response in [other, reordered, stranger] {
            assert_eq!((response.status, response.error()), (StatusCode::CONFLICT, "command_conflict".to_owned()));
        }
        let shown = shown(&app, &anna, asset).await;
        assert_eq!((&shown["favourite"], &shown["archived"]), (&json!(true), &json!(false)));
    }

    #[tokio::test]
    async fn edits_of_assets_the_user_cannot_see_change_nothing() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let annas = asset(&app, &anna).await;
        let bens = asset(&app, &ben).await;
        let hidden = asset(&app, &anna).await;
        app.sql("UPDATE assets SET primary_resource_id = NULL WHERE id = ?1", [hidden.to_string()]).await;
        let unknown = Uuid::now_v7();
        let id = Uuid::now_v7();
        let favour = json!({ "type": "setFavourite", "assetIds": [annas, bens, hidden, unknown], "favourite": true });

        let response = command_with(&app, &anna, id, &favour).await;
        let caption = command(&app, &anna, &json!({ "type": "setCaption", "assetId": bens, "caption": "Mine" })).await;

        let missing = |ids: &[Uuid]| (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!(ids));
        assert_eq!(refused(&response), missing(&[bens, hidden, unknown]));
        assert_eq!(refused(&caption), missing(&[bens]));
        assert_eq!(
            app.query_i64("SELECT count(*) FROM assets WHERE favourite = 1 OR caption IS NOT NULL", []).await,
            0
        );
        assert_eq!(app.query_i64("SELECT count(*) FROM commands", []).await, 0, "a refused command is not recorded");

        let retried =
            command_with(&app, &anna, id, &json!({ "type": "setFavourite", "assetIds": [annas], "favourite": true }))
                .await;
        assert_eq!(retried.status, StatusCode::OK, "a refused id may be used again");
    }

    #[tokio::test]
    async fn a_deletion_wins_over_an_edit() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let kept = asset(&app, &anna).await;
        let trashed = asset(&app, &anna).await;
        app.sql(
            "UPDATE assets SET trashed_at = 1, trashed_by = ?1 WHERE id = ?2",
            [anna.id.clone(), trashed.to_string()],
        )
        .await;
        let id = Uuid::now_v7();
        let favour = json!({ "type": "setFavourite", "assetIds": [kept, trashed], "favourite": true });

        let response = command_with(&app, &anna, id, &favour).await;
        let caption =
            command(&app, &anna, &json!({ "type": "setCaption", "assetId": trashed, "caption": "Late" })).await;
        let archive =
            command(&app, &anna, &json!({ "type": "setArchived", "assetIds": [trashed], "archived": true })).await;

        let in_trash = (StatusCode::CONFLICT, "asset_trashed".to_owned(), json!([trashed]));
        assert_eq!(refused(&response), in_trash);
        assert_eq!(refused(&caption), in_trash);
        assert_eq!(refused(&archive), in_trash);
        assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE favourite = 1 OR archived = 1", []).await, 0);

        app.sql("UPDATE assets SET trashed_at = NULL, trashed_by = NULL", []).await;
        assert_eq!(command_with(&app, &anna, id, &favour).await.status, StatusCode::OK, "applied once restored");
    }

    #[tokio::test]
    async fn the_display_switches_to_the_raw_only_where_there_is_one() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let pair = asset(&app, &anna).await;
        let single = asset(&app, &anna).await;
        app.sql("INSERT INTO blobs (sha256, size, created_at) VALUES (?1, 3, 0)", ["b".repeat(64)]).await;
        app.sql(
            "INSERT INTO resources (id, asset_id, blob_sha256, role, metadata, metadata_version, kind, camera_raw, width, \
               height, created_at) \
             VALUES (?1, ?2, ?3, 'alternate_photo', '{}', 1, 'image', 1, 6000, 4000, 0)",
            [Uuid::now_v7().to_string(), pair.to_string(), "b".repeat(64)],
        )
        .await;
        app.sql("UPDATE resources SET width = 4000, height = 3000 WHERE role = 'photo'", []).await;
        let size = |shown: &Value| (shown["width"].clone(), shown["height"].clone());

        let refused_raw =
            command(&app, &anna, &json!({ "type": "setDisplay", "assetIds": [pair, single], "display": "raw" })).await;
        assert_eq!(refused(&refused_raw), (StatusCode::CONFLICT, "no_raw".to_owned(), json!([single])));
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs", []).await, 0);

        let raw = command(&app, &anna, &json!({ "type": "setDisplay", "assetIds": [pair], "display": "raw" })).await;
        assert_eq!(raw.status, StatusCode::OK);
        let raw = shown(&app, &anna, pair).await;
        assert_eq!((&raw["display"], size(&raw)), (&json!("raw"), (json!(6000), json!(4000))));
        let queued = "SELECT count(*) FROM jobs WHERE kind = 'derive' AND priority = 0 AND payload = ?1";
        assert_eq!(
            app.query_i64(queued, [format!(r#"{{"asset":"{pair}"}}"#)]).await,
            1,
            "the renditions are made again"
        );

        let processed =
            command(&app, &anna, &json!({ "type": "setDisplay", "assetIds": [pair, single], "display": "processed" }))
                .await;
        assert_eq!(processed.status, StatusCode::OK);
        let processed = shown(&app, &anna, pair).await;
        assert_eq!((&processed["display"], size(&processed)), (&json!("processed"), (json!(4000), json!(3000))));
    }

    #[tokio::test]
    async fn rejects_malformed_commands() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let id = asset(&app, &anna).await;
        let too_many: Vec<Uuid> = (0..1001).map(|_| Uuid::now_v7()).collect();
        let bodies = [
            json!({ "id": "6ba7b810-9dad-41d1-80b4-00c04fd430c8", "command": { "type": "setFavourite", "assetIds": [id], "favourite": true } }),
            json!({ "id": "nope", "command": { "type": "setFavourite", "assetIds": [id], "favourite": true } }),
            json!({ "command": { "type": "setFavourite", "assetIds": [id], "favourite": true } }),
            json!({ "id": Uuid::now_v7(), "command": { "type": "setFavourite", "assetIds": [], "favourite": true } }),
            json!({ "id": Uuid::now_v7(), "command": { "type": "setFavourite", "assetIds": too_many, "favourite": true } }),
            json!({ "id": Uuid::now_v7(), "command": { "type": "setFavourite", "assetIds": [id] } }),
            json!({ "id": Uuid::now_v7(), "command": { "type": "explode", "assetIds": [id] } }),
            json!({ "id": Uuid::now_v7(), "command": { "type": "setDisplay", "assetIds": [id], "display": "jpeg" } }),
            json!({ "id": Uuid::now_v7(), "command": { "type": "setArchived", "assetIds": [id], "archived": true }, "at": 1 }),
        ];
        for body in bodies {
            let response = app.send(request(Method::POST, "/api/commands").session(&anna).json(&body)).await;
            assert_eq!(
                (response.status, response.error()),
                (StatusCode::BAD_REQUEST, "invalid_request".to_owned()),
                "{body}"
            );
        }
        for caption in ["a".repeat(2001), "bell\u{7}".to_owned()] {
            let response =
                command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": caption })).await;
            assert_eq!((response.status, response.error()), (StatusCode::BAD_REQUEST, "invalid_caption".to_owned()));
        }
        let longest =
            command(&app, &anna, &json!({ "type": "setCaption", "assetId": id, "caption": "ü".repeat(2000) })).await;
        assert_eq!(longest.status, StatusCode::OK);
        let repeated: Vec<Uuid> = std::iter::repeat_n(id, 1001).collect();
        let response =
            command(&app, &anna, &json!({ "type": "setFavourite", "assetIds": repeated, "favourite": true })).await;
        assert_eq!(response.status, StatusCode::OK);
        let anonymous = app
            .send(request(Method::POST, "/api/commands").json(&json!({ "id": Uuid::now_v7(), "command": { "type": "setArchived", "assetIds": [id], "archived": true } })))
            .await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn any_member_trashes_and_restores_a_shared_asset_and_the_first_who_trashed_it_is_kept() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let id = asset(&app, &anna).await;
        move_to(&app, &anna, &[id], "shared").await;
        let trashed_by = "SELECT trashed_by FROM assets";

        let trashed = command(&app, &ben, &json!({ "type": "trash", "assetIds": [id] })).await;
        let first = shown(&app, &anna, id).await["trashedAt"].clone();
        let again = command(&app, &anna, &json!({ "type": "trash", "assetIds": [id] })).await;

        assert_eq!((trashed.status, again.status), (StatusCode::OK, StatusCode::OK));
        assert!(first.is_string(), "every member sees it in the trash");
        assert_eq!(shown(&app, &anna, id).await["trashedAt"], first);
        assert_eq!(app.query_text(trashed_by).await, ben.id, "the contributor can tell who deleted it");

        let restored = command(&app, &anna, &json!({ "type": "restore", "assetIds": [id] })).await;
        assert_eq!(restored.status, StatusCode::OK);
        assert_eq!(shown(&app, &ben, id).await["trashedAt"], Value::Null);
        let seq = app.query_i64("SELECT seq FROM assets", []).await;
        command(&app, &ben, &json!({ "type": "restore", "assetIds": [id] })).await;
        assert_eq!(
            app.query_i64("SELECT seq FROM assets", []).await,
            seq,
            "restoring what is not in the trash changes nothing"
        );
    }

    #[tokio::test]
    async fn only_members_trash_and_restore() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let id = asset(&app, &anna).await;
        let unknown = Uuid::now_v7();

        let trash = command(&app, &ben, &json!({ "type": "trash", "assetIds": [id] })).await;
        let restore = command(&app, &ben, &json!({ "type": "restore", "assetIds": [id] })).await;
        let partly = command(&app, &anna, &json!({ "type": "trash", "assetIds": [id, unknown] })).await;

        assert_eq!(refused(&trash), (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([id])));
        assert_eq!(refused(&restore), (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([id])));
        assert_eq!(refused(&partly), (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([unknown])));
        assert_eq!(app.query_i64("SELECT count(*) FROM assets WHERE trashed_at IS NOT NULL", []).await, 0);
    }

    #[tokio::test]
    async fn only_assets_in_the_trash_are_deleted_for_good_and_in_the_shared_library_only_by_their_contributor() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (shared, kept) = (asset(&app, &anna).await, asset(&app, &anna).await);
        move_to(&app, &anna, &[shared], "shared").await;
        command(&app, &ben, &json!({ "type": "trash", "assetIds": [shared] })).await;

        let by_member = command(&app, &ben, &json!({ "type": "deletePermanently", "assetIds": [shared] })).await;
        let not_trashed =
            command(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [shared, kept] })).await;
        assert_eq!(refused(&by_member), (StatusCode::FORBIDDEN, "delete_forbidden".to_owned(), json!([shared])));
        assert_eq!(refused(&not_trashed), (StatusCode::CONFLICT, "asset_not_trashed".to_owned(), json!([kept])));
        assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 2);

        let deleted = command(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [shared] })).await;

        assert_eq!(deleted.status, StatusCode::OK);
        let gone = app.send(request(Method::GET, &format!("/api/assets/{shared}")).session(&anna).empty()).await;
        assert_eq!(gone.status, StatusCode::NOT_FOUND);
        assert_eq!(
            app.query_i64("SELECT count(*) FROM file_removals", []).await,
            1,
            "the derived files; the original is shared"
        );
        assert_eq!(app.query_i64("SELECT count(*) FROM jobs WHERE kind = 'remove_files'", []).await, 1);
    }

    #[tokio::test]
    async fn the_owner_of_a_personal_library_deletes_whatever_it_holds() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let id = asset(&app, &anna).await;
        app.sql("UPDATE assets SET contributor_id = ?1", [ben.id.clone()]).await;
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [id] })).await;

        let deleted = command(&app, &anna, &json!({ "type": "deletePermanently", "assetIds": [id] })).await;

        assert_eq!(deleted.status, StatusCode::OK);
        assert_eq!(app.query_i64("SELECT count(*) FROM assets", []).await, 0);
    }

    #[tokio::test]
    async fn any_member_picks_the_key_photo_of_a_stack_in_their_library() {
        let app = TestApp::new();
        let anna = app.sign_up("anna", false).await;
        let ben = app.sign_up("ben", false).await;
        let carl = app.sign_up("carl", false).await;
        shared_with(&app, &anna, &[&ben]).await;
        let (first, second, alone) = (asset(&app, &anna).await, asset(&app, &anna).await, asset(&app, &anna).await);
        move_to(&app, &anna, &[first, second, alone], "shared").await;
        let stack = Uuid::now_v7();
        app.sql(
            "INSERT INTO stacks (id, library_id, kind, burst_id, key_asset_id, created_at, seq) \
             SELECT ?1, library_id, 'burst', 'b', id, 0, 1 FROM assets WHERE id = ?2",
            [stack.to_string(), first.to_string()],
        )
        .await;
        app.sql(
            "UPDATE assets SET stack_id = ?1 WHERE id IN (?2, ?3)",
            [stack.to_string(), first.to_string(), second.to_string()],
        )
        .await;
        let key = "SELECT key_asset_id = ?1 FROM stacks";

        let picked = command(&app, &ben, &json!({ "type": "setStackKey", "assetId": second })).await;

        assert_eq!(picked.status, StatusCode::OK, "{:?}", picked.body);
        assert_eq!(app.query_i64(key, [second.to_string()]).await, 1);
        let seq = app.query_i64("SELECT seq FROM stacks", []).await;
        assert!(seq > 1, "the stack syncs again");
        command(&app, &anna, &json!({ "type": "setStackKey", "assetId": second })).await;
        assert_eq!(
            app.query_i64("SELECT seq FROM stacks", []).await,
            seq,
            "an unchanged key leaves the stack as it is"
        );

        let unstacked = command(&app, &anna, &json!({ "type": "setStackKey", "assetId": alone })).await;
        assert_eq!((unstacked.status, unstacked.error()), (StatusCode::CONFLICT, "asset_not_stacked".to_owned()));
        let outsider = command(&app, &carl, &json!({ "type": "setStackKey", "assetId": first })).await;
        assert_eq!(refused(&outsider), (StatusCode::NOT_FOUND, "assets_not_found".to_owned(), json!([first])));
        command(&app, &anna, &json!({ "type": "trash", "assetIds": [first] })).await;
        let trashed = command(&app, &anna, &json!({ "type": "setStackKey", "assetId": first })).await;
        assert_eq!(refused(&trashed), (StatusCode::CONFLICT, "asset_trashed".to_owned(), json!([first])));
        assert_eq!(app.query_i64(key, [second.to_string()]).await, 1, "a refused command changed nothing");
    }
}
