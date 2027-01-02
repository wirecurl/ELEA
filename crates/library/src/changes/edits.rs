//! Edits of photos. The server keeps the last one, so each change notes what its photos show then, however often it is
//! applied and whatever the server has of it already.

use elea_color::Base;
use elea_editing::{EditorStep, Settings};
use elea_protocol::{
    AdjustmentMode, Adjustments, AssetSelection, Command, CommandRequest, EYES_SINCE, MASKS_SINCE, MAX_AMOUNT,
    PERSPECTIVE_SINCE, PhotoEdit, PhotoEditUndo, PhotoTurn, PhotosAdjustment, RAW_PROCESS, RAW_SINCE, RETOUCH_SINCE,
    VERSIONS_SINCE,
};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Names, Request};
use crate::store::show_edit;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditChange {
    pub request: EditRequest,
    pub photos: Vec<EditedPhoto>,
    /// Also of a photo that is not among them, since it was edited again before this was undone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Names>,
    /// What this version did not know of the edits its photo had here or on the server when the user saved it, and which
    /// that may overwrite. An earlier version left it out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub over: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub(crate) enum EditRequest {
    /// Clockwise, as the photos are shown.
    Turn {
        quarters: u8,
    },
    /// With what one photo went through in the editor.
    Edit {
        steps: Vec<EditorStep>,
        /// Whether it was made by a version that would have shown a perspective.
        #[serde(default)]
        knows_perspective: bool,
        /// The same for masks.
        #[serde(default)]
        knows_masks: bool,
        /// The same for spots.
        #[serde(default)]
        knows_spots: bool,
        /// The same for red eyes.
        #[serde(default)]
        knows_eyes: bool,
        /// The same for the light behind a RAW.
        #[serde(default)]
        knows_light: bool,
    },
    /// Queued by an earlier version, whose editor only turned and cropped.
    Save {
        steps: Vec<PhotoEdit>,
    },
    Reset,
    /// Lays a look or the correction over the photos, fitted to each of them unless it is exact.
    Style {
        adjustments: Box<Adjustments>,
        name: Option<String>,
        strength: f64,
        exact: bool,
    },
    /// Gives the photos the light and colour copied from another.
    Paste {
        /// An edit with nothing but those. An earlier version left it out, whose photos all have them as they were copied.
        #[serde(default)]
        copied: Option<Settings>,
    },
    Undo {
        command: Uuid,
    },
}

/// What a photo shows after a change; its file as it is without an edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditedPhoto {
    pub id: String,
    pub edit: Option<Settings>,
    /// When the user last edited it, in seconds since 1970; `None` without an edit or as long as nobody has said.
    #[serde(default)]
    pub own_edit_at: Option<i64>,
}

/// What a change of edits did, to be undone while nothing edited the photos again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditUndo {
    pub command: Uuid,
    pub before: Vec<EditedPhoto>,
    pub after: Vec<EditedPhoto>,
    /// What takes back the names that came with it.
    pub names: Option<Names>,
}

impl EditChange {
    /// As [`super::Change::request`].
    pub(super) fn request(&self, id: Uuid, editing: u32) -> Option<Request> {
        let ids = || self.photos.iter().map(|photo| Uuid::parse_str(&photo.id).ok()).collect::<Option<Vec<_>>>();
        let command = match &self.request {
            EditRequest::Turn { quarters } => {
                Command::TurnPhotos(PhotoTurn { asset_ids: ids()?, quarter_turns: *quarters })
            }
            EditRequest::Style { adjustments, name, strength, exact } => {
                Command::AdjustPhotos(Box::new(PhotosAdjustment {
                    asset_ids: ids()?,
                    adjustments: (**adjustments).clone(),
                    strength: *strength,
                    mode: AdjustmentMode::Style,
                    exact: *exact,
                    style: None,
                    name: name.clone(),
                    raw: None,
                }))
            }
            EditRequest::Paste { copied } => return self.pasting(id, &ids()?, copied.as_ref()),
            EditRequest::Reset => Command::ResetPhotoEdit(AssetSelection { asset_ids: ids()? }),
            EditRequest::Undo { command } => Command::UndoPhotoEdit(PhotoEditUndo { command_id: *command }),
            EditRequest::Edit { steps, knows_perspective, knows_masks, knows_spots, knows_eyes, knows_light } => {
                let says_perspective = *knows_perspective && editing >= PERSPECTIVE_SINCE;
                let says_masks = *knows_masks && editing >= MASKS_SINCE;
                let says_spots = *knows_spots && editing >= RETOUCH_SINCE;
                let says_eyes = *knows_eyes && editing >= EYES_SINCE;
                let says_light = *knows_light && editing >= RAW_SINCE;
                let keep = self.names.as_ref().filter(|_| editing >= VERSIONS_SINCE).and_then(Names::to_keep);
                return self.saving(id, steps, keep, |edit| {
                    let edit = if says_perspective { Settings::with_perspective(edit) } else { edit };
                    let edit = if says_masks { Settings::telling_masks(edit) } else { edit };
                    let edit = if says_spots { Settings::telling_spots(edit) } else { edit };
                    let edit = if says_eyes { Settings::telling_eyes(edit) } else { edit };
                    if says_light { Settings::telling_light(edit) } else { edit }
                });
            }
            EditRequest::Save { steps } => {
                let edit = self.photos.first()?.edit.as_ref();
                let step = |step| EditorStep { edit: Settings::with_geometry(edit, step), preset: None };
                return self.saving(id, &steps.iter().map(step).collect::<Vec<_>>(), None, |edit| edit);
            }
        };
        Some(Request::Command(CommandRequest { id, command }))
    }

    /// As JSON for the same reason as [`Self::saving`].
    fn pasting(&self, id: Uuid, asset_ids: &[Uuid], copied: Option<&Settings>) -> Option<Request> {
        let copied = copied.or(self.photos.first()?.edit.as_ref())?;
        let [adjustments, style] = copied.colour();
        let mut command = json!({
            "type": "adjustPhotos", "assetIds": asset_ids, "adjustments": adjustments, "strength": MAX_AMOUNT,
            "mode": AdjustmentMode::Replace, "style": style,
        });
        // An older server refuses the word.
        if copied.base() == Base::Light {
            command["raw"] = json!(RAW_PROCESS);
        }
        Some(Request::Edit(json!({ "id": id, "command": command })))
    }

    /// Written as JSON, since the types of the protocol would leave out light and colour of a later version.
    fn saving(
        &self,
        id: Uuid,
        steps: &[EditorStep],
        keep: Option<Value>,
        told: impl Fn(Value) -> Value,
    ) -> Option<Request> {
        let step = |EditorStep { edit, preset }: &EditorStep| {
            let (edit, style) = Settings::to_send(edit.as_ref());
            json!({ "edit": told(edit), "style": style, "name": preset })
        };
        let photo = self.photos.first()?;
        let (edit, style) = Settings::to_send(photo.edit.as_ref());
        let mut command = json!({
            "type": "setPhotoEdit", "assetId": Uuid::parse_str(&photo.id).ok()?, "edit": told(edit), "style": style,
            "steps": steps.iter().map(step).collect::<Vec<_>>(),
        });
        // A server before versions refuses to hear of any.
        if let Some(keep) = keep {
            command["keep"] = keep;
        }
        Some(Request::Edit(json!({ "id": id, "command": command })))
    }

    pub(super) fn apply(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        self.photos.iter().try_for_each(|photo| show_edit(transaction, photo))?;
        self.names.iter().try_for_each(|names| names.apply(transaction))
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::{EDITING, Perspective, PhotoEditChange};

    use super::*;
    use crate::changes::Change;
    use crate::{Error, ErrorKind};

    fn read(change: &EditChange) -> PhotoEditChange {
        let Some(Request::Edit(sent)) = change.request(Uuid::now_v7(), EDITING) else { panic!("an edit as JSON") };
        let command = serde_json::from_value::<CommandRequest>(sent).expect("the server takes it").command;
        let Command::SetPhotoEdit(read) = command else { panic!("an edit") };
        *read
    }

    fn edited(id: Uuid, edit: Option<Settings>) -> EditedPhoto {
        EditedPhoto { id: id.to_string(), edit, own_edit_at: Some(1) }
    }

    fn saved(steps: Vec<EditorStep>) -> EditRequest {
        EditRequest::Edit {
            steps,
            knows_perspective: true,
            knows_masks: true,
            knows_spots: true,
            knows_eyes: true,
            knows_light: true,
        }
    }

    /// Without a perspective, masks, spots, eyes and the light behind a RAW, which it says.
    fn untilted() -> PhotoEdit {
        PhotoEdit {
            perspective: Some(Perspective::default()),
            masks: Some(Vec::new()),
            retouch: Some(Vec::new()),
            eyes: Some(Vec::new()),
            raw: Some(0),
            ..PhotoEdit::none()
        }
    }

    fn edit(adjustments: Value, style: Value) -> Option<Settings> {
        Settings::made(None, &PhotoEdit::none(), [adjustments, style])
    }

    #[test]
    fn what_the_editor_saves_is_the_command_the_server_reads() {
        let style = json!({ "strength": 100.0, "name": "Mine", "fitted": { "tint": 4.0 } });
        let steps = vec![
            EditorStep { edit: None, preset: None },
            EditorStep { edit: edit(json!({ "tint": 4.0 }), style.clone()), preset: Some("Mine".to_owned()) },
        ];
        let photo = EditedPhoto { id: Uuid::now_v7().to_string(), edit: steps[1].edit.clone(), own_edit_at: Some(1) };
        let PhotoEditChange { edit, style: sent, steps, .. } =
            read(&EditChange { request: saved(steps), photos: vec![photo], names: None, over: Vec::new() });
        assert_eq!((edit.adjustments.tint, json!(sent)), (4.0, style));
        assert_eq!((&steps[0].edit, &steps[0].style, &steps[0].name), (&untilted(), &None, &None));
        assert_eq!((&steps[1].edit, &steps[1].style), (&edit, &sent), "the server refuses other steps");
        assert_eq!(steps[1].name.as_deref(), Some("Mine"));
    }

    #[test]
    fn a_crop_an_earlier_version_queued_is_still_sent_with_the_light_the_photo_had() {
        let light = json!({ "exposure": 0.300_000_000_000_000_04 });
        let edit = Settings::of(json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
            "crop": { "left": 0.25, "top": 0.0, "width": 0.5, "height": 1.0 }, "adjustments": light,
        }));
        let shown = Settings::geometry_of(edit.as_ref());
        let photo = json!({ "id": Uuid::now_v7(), "edit": edit });
        let steps = vec![PhotoEdit::none().turned_by(1), PhotoEdit { crop: shown.crop, ..PhotoEdit::none() }];
        let queued = json!({ "request": { "edit": "save", "steps": steps }, "photos": [photo] });
        let change: EditChange = serde_json::from_value(queued).expect("what it queued");
        let PhotoEditChange { edit, style, steps, .. } = read(&change);
        assert_eq!(style, None, "so the photo keeps the one it has");
        assert_eq!(edit, shown);
        assert_eq!(steps.last().map(|step| &step.edit), Some(&edit), "the server refuses other steps");
        assert_eq!(steps[0].edit.adjustments, shown.adjustments);
    }

    #[test]
    fn an_edit_queued_before_there_was_more_does_not_claim_that_there_is_none() {
        let photo = json!({ "id": Uuid::now_v7(), "edit": null });
        let queued =
            json!({ "request": { "edit": "edit", "steps": [{ "edit": null, "preset": null }] }, "photos": [photo] });
        let change = read(&serde_json::from_value(queued).expect("what it queued"));
        assert_eq!((change.edit.perspective, change.steps[0].edit.perspective), (None, None), "the server decides");
        assert_eq!((change.edit.masks, change.steps[0].edit.masks.clone()), (None, None));
        assert_eq!((change.edit.retouch, change.steps[0].edit.retouch.clone()), (None, None));
        assert_eq!((change.edit.eyes, change.steps[0].edit.eyes.clone()), (None, None));
        assert_eq!((change.edit.raw, change.steps[0].edit.raw), (None, None));
    }

    #[test]
    fn only_a_server_that_draws_something_is_told_that_there_is_none() {
        let photo = EditedPhoto { id: Uuid::now_v7().to_string(), edit: None, own_edit_at: None };
        let steps = vec![EditorStep { edit: None, preset: None }];
        let change = EditChange { request: saved(steps), photos: vec![photo], names: None, over: Vec::new() };
        let fields = [
            ("masks", MASKS_SINCE, json!([])),
            ("retouch", RETOUCH_SINCE, json!([])),
            ("eyes", EYES_SINCE, json!([])),
            ("raw", RAW_SINCE, json!(0)),
        ];
        for (field, since, none) in fields {
            for (editing, told) in [(since - 1, Value::Null), (since, none)] {
                let Some(Request::Edit(sent)) = change.request(Uuid::now_v7(), editing) else {
                    panic!("an edit as JSON")
                };
                let command = &sent["command"];
                assert_eq!((&command["edit"][field], &command["steps"][0]["edit"][field]), (&told, &told));
            }
        }
    }

    #[test]
    fn an_edit_of_a_photo_changed_elsewhere_is_told_as_one() {
        let edit = Change::Edit(EditChange { request: saved(vec![]), photos: vec![], names: None, over: Vec::new() });
        assert_eq!(edit.failure(&Error::PictureChanged), ErrorKind::EditOutdated);
        assert_eq!(edit.failure(&Error::NotAPhoto), ErrorKind::NotAPhoto);
        assert_eq!(Change::Trash { ids: vec![] }.failure(&Error::PictureChanged), ErrorKind::PictureChanged);
    }

    #[test]
    fn a_style_goes_to_all_photos_in_one_command() {
        let photos = [Uuid::now_v7(), Uuid::now_v7()];
        let adjustments = Adjustments { contrast: 0.1 + 0.2, ..Adjustments::default() };
        let request = EditRequest::Style {
            adjustments: Box::new(adjustments.clone()),
            name: Some("Mine".to_owned()),
            strength: 40.0,
            exact: true,
        };
        let edited = photos.map(|id| edited(id, edit(json!({ "tint": 4.0 }), json!(null))));
        let change = EditChange { request, photos: edited.to_vec(), names: None, over: Vec::new() };
        let kept: EditChange = serde_json::from_str(&json!(change).to_string()).expect("as the store keeps it");
        let Some(Request::Command(CommandRequest { command: Command::AdjustPhotos(sent), .. })) =
            kept.request(Uuid::now_v7(), EDITING)
        else {
            panic!("a style")
        };
        assert_eq!((sent.asset_ids, sent.adjustments), (photos.to_vec(), adjustments));
        assert_eq!((sent.strength, sent.mode, sent.exact), (40.0, AdjustmentMode::Style, true));
        assert_eq!((sent.style, sent.name.as_deref()), (None, Some("Mine")));
    }

    #[test]
    fn copied_light_and_colour_go_to_all_photos_in_one_command() {
        let photos = [Uuid::now_v7(), Uuid::now_v7()];
        let style = json!({ "strength": 100.0, "name": "Mine", "fitted": { "tint": 4.0 }, "grain": 2 });
        let copied = [json!({ "tint": 4.0, "haze": 3 }), style.clone()];
        let mut edited =
            photos.map(|id| edited(id, Settings::made(None, &PhotoEdit::none().turned_by(1), copied.clone())));
        let change = EditChange {
            request: EditRequest::Paste { copied: None },
            photos: edited.to_vec(),
            names: None,
            over: Vec::new(),
        };
        let kept: EditChange = serde_json::from_str(&json!(change).to_string()).expect("as the store keeps it");
        let Some(Request::Edit(sent)) = kept.request(Uuid::now_v7(), EDITING) else { panic!("an edit as JSON") };
        assert_eq!((&sent["command"]["assetIds"], &sent["command"]["style"]), (&json!(photos), &style));
        assert_eq!(sent["command"]["adjustments"], copied[0], "also what this version does not know");

        for photo in &mut edited {
            photo.edit = edit(json!({ "tint": 4.0 }), json!(null));
        }
        let change = EditChange {
            request: EditRequest::Paste { copied: None },
            photos: edited.to_vec(),
            names: None,
            over: Vec::new(),
        };
        let Some(Request::Edit(sent)) = change.request(Uuid::now_v7(), EDITING) else { panic!("an edit as JSON") };
        let command = serde_json::from_value::<CommandRequest>(sent).expect("the server takes it").command;
        let Command::AdjustPhotos(sent) = command else { panic!("light and colour") };
        assert_eq!((sent.asset_ids, sent.adjustments.tint, sent.style), (photos.to_vec(), 4.0, None));
        assert_eq!((sent.strength, sent.mode), (100.0, AdjustmentMode::Replace));

        // As it was copied from the light behind a RAW, whatever became of it on the first photo.
        let copied = Settings::of(json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0, "adjustments": { "temperature": 60.0 }, "raw": 1,
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        }));
        let change = EditChange {
            request: EditRequest::Paste { copied },
            photos: edited.to_vec(),
            names: None,
            over: Vec::new(),
        };
        let kept: EditChange = serde_json::from_str(&json!(change).to_string()).expect("as the store keeps it");
        let Some(Request::Edit(sent)) = kept.request(Uuid::now_v7(), EDITING) else { panic!("an edit as JSON") };
        assert_eq!(
            (&sent["command"]["adjustments"], &sent["command"]["raw"]),
            (&json!({ "temperature": 60.0 }), &json!(1))
        );

        let queued = json!({ "request": { "edit": "paste" }, "photos": edited });
        let earlier: EditChange = serde_json::from_value(queued).expect("what an earlier version queued");
        let Some(Request::Edit(sent)) = earlier.request(Uuid::now_v7(), EDITING) else { panic!("an edit as JSON") };
        assert_eq!((&sent["command"]["adjustments"], sent["command"].get("raw")), (&json!({ "tint": 4.0 }), None));
    }

    #[test]
    fn an_edit_back_to_the_file_is_sent_whole() {
        let photo = EditedPhoto { id: Uuid::now_v7().to_string(), edit: None, own_edit_at: None };
        let steps = vec![EditorStep { edit: None, preset: None }];
        let change = read(&EditChange { request: saved(steps), photos: vec![photo], names: None, over: Vec::new() });
        assert_eq!((change.edit, change.style), (untilted(), None));
    }
}
