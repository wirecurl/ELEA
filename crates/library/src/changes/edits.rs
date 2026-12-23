//! Edits of photos. The server keeps the last one, so each change notes what its photos show then, however often it is
//! applied and whatever the server has of it already.

use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use elea_protocol::{AssetSelection, Command, CommandRequest, PhotoEdit, PhotoEditUndo, PhotoTurn};

use super::Request;
use crate::edits::Settings;
use crate::store::show_edit;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditChange {
    pub request: EditRequest,
    pub photos: Vec<EditedPhoto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case")]
pub(crate) enum EditRequest {
    /// Clockwise, as the photos are shown.
    Turn {
        quarters: u8,
    },
    /// With the turns and crops one photo went through in the editor.
    Save {
        steps: Vec<PhotoEdit>,
    },
    Reset,
    Undo {
        command: Uuid,
    },
}

/// What a photo shows after a change; its file as it is without an edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditedPhoto {
    pub id: String,
    pub edit: Option<Settings>,
}

/// What a change of edits did, to be undone while nothing edited the photos again.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct EditUndo {
    pub command: Uuid,
    pub before: Vec<EditedPhoto>,
    pub after: Vec<EditedPhoto>,
}

impl EditChange {
    /// `None` when it names something that is no Elea id.
    pub(super) fn request(&self, id: Uuid) -> Option<Request> {
        let ids = || self.photos.iter().map(|photo| Uuid::parse_str(&photo.id).ok()).collect::<Option<Vec<_>>>();
        let command = match &self.request {
            EditRequest::Turn { quarters } => {
                Command::TurnPhotos(PhotoTurn { asset_ids: ids()?, quarter_turns: *quarters })
            }
            EditRequest::Reset => Command::ResetPhotoEdit(AssetSelection { asset_ids: ids()? }),
            EditRequest::Undo { command } => Command::UndoPhotoEdit(PhotoEditUndo { command_id: *command }),
            EditRequest::Save { steps } => {
                let photo = self.photos.first()?;
                return Some(Request::Edit(saving(id, Uuid::parse_str(&photo.id).ok()?, photo.edit.as_ref(), steps)));
            }
        };
        Some(Request::Command(CommandRequest { id, command }))
    }

    pub(super) fn apply(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        self.photos.iter().try_for_each(|photo| show_edit(transaction, &photo.id, photo.edit.as_ref()))
    }
}

/// Written as JSON, since the types of the protocol would leave out light and colour of a later version.
fn saving(id: Uuid, asset: Uuid, edit: Option<&Settings>, steps: &[PhotoEdit]) -> Value {
    let steps: Vec<Value> = steps.iter().map(|step| json!({ "edit": Settings::to_send(edit, step) })).collect();
    let edit = Settings::to_send(edit, &Settings::geometry_of(edit));
    json!({ "id": id, "command": { "type": "setPhotoEdit", "assetId": asset, "edit": edit, "steps": steps } })
}

#[cfg(test)]
mod tests {
    use elea_protocol::PhotoEditChange;

    use super::*;

    #[test]
    fn a_saved_edit_is_the_command_the_server_reads() {
        let light = json!({ "exposure": 0.300_000_000_000_000_04 });
        let edit = Settings::of(json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0,
            "crop": { "left": 0.25, "top": 0.0, "width": 0.5, "height": 1.0 }, "adjustments": light,
        }));
        let shown = Settings::geometry_of(edit.as_ref());
        let photo = EditedPhoto { id: Uuid::now_v7().to_string(), edit };
        let steps = vec![PhotoEdit::none().turned_by(1), PhotoEdit { crop: shown.crop, ..PhotoEdit::none() }];
        let change = EditChange { request: EditRequest::Save { steps }, photos: vec![photo] };
        let Some(Request::Edit(sent)) = change.request(Uuid::now_v7()) else { panic!("an edit as JSON") };

        let Command::SetPhotoEdit(read) =
            serde_json::from_value::<CommandRequest>(sent).expect("the server takes it").command
        else {
            panic!("an edit")
        };
        let PhotoEditChange { edit, steps, .. } = *read;
        assert_eq!(edit, shown);
        assert_eq!(steps.last().map(|step| &step.edit), Some(&edit), "the server refuses other steps");
        assert_eq!(steps[0].edit.adjustments, shown.adjustments);
    }

    #[test]
    fn an_edit_back_to_the_file_is_sent_whole() {
        let photo = EditedPhoto { id: Uuid::now_v7().to_string(), edit: None };
        let steps = vec![PhotoEdit::none()];
        let change = EditChange { request: EditRequest::Save { steps }, photos: vec![photo] };
        let Some(Request::Edit(sent)) = change.request(Uuid::now_v7()) else { panic!("an edit as JSON") };
        let read: CommandRequest = serde_json::from_value(sent).expect("the server takes it");
        assert!(matches!(read.command, Command::SetPhotoEdit(change) if change.edit == PhotoEdit::none()));
    }
}
