use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use elea_library::{Amounts, Base, Darkroom, Editor, Library, Settings, Subjects, WideRoom};
use elea_protocol::{Adjustments, Grain, MAX_AMOUNT};

use super::Edited;
use super::close_up::Refinement;
use super::looks::Seated;
use super::negative::{Corners, Development, Framing, Negative, corners, grain};
use crate::{Engine, Problem};

/// Why a photo cannot be edited here now. It shows as the server draws it, and its edit can still be reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditLock {
    /// A later version of the app made the edit.
    Later,
    /// The edit has something this app cannot draw yet, as other apps of the same version do.
    NotYet,
    /// The look of the edit is not kept here and cannot be fetched now.
    LookAway,
}

/// What comes of opening a photo to edit it.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Opening {
    Ready { editor: Arc<PhotoEditor> },
    Locked { lock: EditLock },
}

/// What an editor shows now and what can be done with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the state")]
pub struct EditState {
    pub can_undo: bool,
    pub can_redo: bool,
    /// Whether closing would lose something.
    pub is_changed: bool,
    /// Whether there is something to save: a change, or an edit that the server could not draw and is to try again.
    pub is_worth_saving: bool,
    /// Whether the photo shows as its file is.
    pub is_plain: bool,
    /// Whether the edit has light and colour, which are what comparing leaves out.
    pub has_colour: bool,
}

/// What a pattern of grain is made for, beside the size of the picture.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct GrainShape {
    pub size: f64,
    pub roughness: f64,
}

/// An edit as the graphics chip draws it on the [`Negative`] of its editor.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Drawing {
    pub development: Development,
    pub framing: Framing,
    pub corners: Option<Corners>,
    /// What [`PhotoEditor::grain`] is to be asked for; `None` without grain.
    pub grain: Option<GrainShape>,
    /// How much of it there is, 0 to 1.
    pub grain_amount: f32,
    /// Whether the edit asks for another sharpness or noise reduction than the negative last given has.
    pub needs_negative: bool,
    /// The sharpness and the noise reduction it asks for; `None` without any.
    pub refinement: Option<Refinement>,
}

/// What comes of asking for a photo in all its colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Widening {
    /// The negative is another one now.
    Widened,
    /// The server is making the picture: it can be asked for again in a moment.
    Making,
    /// What there is has them all, or is all that can be had.
    Done,
}

/// A photo that is being edited. Nothing of it reaches the library before [`Self::save`].
#[derive(Debug, uniffi::Object)]
pub struct PhotoEditor {
    pub(super) library: Arc<Library>,
    pub(super) key: i64,
    pub(super) editor: Mutex<Editor>,
    pub(super) negative: Mutex<Arc<Negative>>,
    /// Held while one negative is made from another, so that none is lost to one that took longer.
    making: Mutex<()>,
    pub(super) seated: Mutex<Option<Arc<Seated>>>,
}

/// A photo that is being edited as it was at some moment, with all its steps.
#[derive(Debug, uniffi::Object)]
pub struct EditMoment(Editor);

/// The one place that decides what opens here: only what comes out of a [`Drawing`] as the server draws it.
fn lock_of(edit: &Settings) -> Option<EditLock> {
    // Subjects included, which are not drawn here either but no later version is needed for.
    if !edit.is_all_known(Subjects::All) {
        return Some(EditLock::Later);
    }
    let is_drawn = edit.masks().is_empty() && edit.retouching().is_empty() && edit.base() == Base::Picture;
    (!is_drawn).then_some(EditLock::NotYet)
}

pub(super) fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change of what is held is complete by itself.
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

#[uniffi::export]
impl Engine {
    /// Opens a photo to be edited, or says why it does not open here.
    pub fn open_editor(&self, key: i64) -> Result<Opening, Problem> {
        let (editor, room) = loop {
            let edit = self.ask(|library| library.shown_state(key))?;
            if let Some(lock) = edit.as_ref().and_then(lock_of) {
                return Ok(Opening::Locked { lock });
            }
            let opened = self.ask(|library| Ok((library.editor(key)?, library.darkroom(key)?)));
            // Pictures may have been fetched for that, and another device may have edited the photo in the meantime.
            if self.ask(|library| library.shown_state(key))? == edit {
                break opened?;
            }
        };
        if !self.library.development(&room, Base::Picture, editor.adjustments(), &[], false).complete {
            return Ok(Opening::Locked { lock: EditLock::LookAway });
        }
        let negative = Arc::new(Negative::new(Arc::new(room)));
        let library = Arc::clone(&self.library);
        let (editor, negative) = (Mutex::new(editor), Mutex::new(negative));
        let editor = PhotoEditor { library, key, editor, negative, making: Mutex::default(), seated: Mutex::default() };
        Ok(Opening::Ready { editor: Arc::new(editor) })
    }
}

#[uniffi::export]
impl PhotoEditor {
    pub fn state(&self) -> EditState {
        let editor = lock(&self.editor);
        let state = editor.state();
        EditState {
            can_undo: state.can_undo,
            can_redo: state.can_redo,
            is_changed: state.unsaved,
            is_worth_saving: editor.is_worth_saving(),
            is_plain: state.plain,
            has_colour: !editor.adjustments().is_neutral(),
        }
    }

    pub fn moment(&self) -> Arc<EditMoment> {
        Arc::new(EditMoment(lock(&self.editor).clone()))
    }

    /// Has everything as it was at a moment of this editor: what was done since is no step to redo.
    pub fn return_to(&self, moment: &EditMoment) {
        *lock(&self.editor) = moment.0.clone();
    }

    pub fn undo(&self) {
        lock(&self.editor).undo();
    }

    pub fn redo(&self) {
        lock(&self.editor).redo();
    }

    /// Shows the photo as its file is, which can be undone.
    pub fn reset(&self) {
        lock(&self.editor).reset();
    }

    /// The photo with the sharpness and the noise reduction of the edit. Takes a while when those have changed.
    pub fn negative(&self) -> Arc<Negative> {
        let _making = lock(&self.making);
        let amounts = self.amounts();
        let held = Arc::clone(&lock(&self.negative));
        if held.room.amounts() == amounts {
            return held;
        }
        self.hold(&held.room, amounts)
    }

    /// Fetches the photo in all the colours the server draws from, if they are not here yet.
    pub fn widen(&self) -> Widening {
        if lock(&self.negative).is_wide() {
            return Widening::Done;
        }
        match self.library.wide_room(self.key) {
            WideRoom::Ready(room) => {
                let _making = lock(&self.making);
                self.hold(&room, self.amounts());
                Widening::Widened
            }
            WideRoom::Making => Widening::Making,
            WideRoom::None => Widening::Done,
        }
    }

    /// The edit as it is now, coarsely unless `is_fine`, which takes several times as long.
    pub fn drawing(&self, is_fine: bool) -> Drawing {
        let (edit, adjustments) = {
            let editor = lock(&self.editor);
            (editor.geometry(), editor.adjustments().clone())
        };
        self.drawn(&edit, &adjustments, is_fine)
    }

    /// What of the edit shows while the user compares: how the photo lies, without light and colour.
    pub fn plain_drawing(&self) -> Drawing {
        let edit = lock(&self.editor).geometry();
        self.drawn(&edit, &Adjustments::default(), true)
    }

    /// The grain of a picture of this size at its strongest, four bytes a pixel, of which the first two count: 256th parts
    /// of a step of 255 above 32768, high and low. Takes a while.
    pub fn grain(&self, shape: GrainShape, width: u32, height: u32) -> Option<Vec<u8>> {
        let GrainShape { size, roughness } = shape;
        grain(&Grain { amount: MAX_AMOUNT, size, roughness }, width, height)
    }

    /// Saves the edit. Shows at once and reaches the server when it can. What others made of the photo since and nobody
    /// touched here stays.
    pub fn save(&self) -> Result<Edited, Problem> {
        let editor = lock(&self.editor).clone();
        let saved = self.library.save_edit(self.key, &editor, None).map_err(|error| Problem::of(&error, ""))?;
        Ok(saved.into())
    }
}

impl PhotoEditor {
    fn amounts(&self) -> Amounts {
        Amounts::from(lock(&self.editor).adjustments())
    }

    /// Goes on with the photo of `room`.
    fn hold(&self, room: &Darkroom, amounts: Amounts) -> Arc<Negative> {
        let negative = Arc::new(Negative::new(Arc::new(room.redone(room.retouching(), amounts))));
        *lock(&self.negative) = Arc::clone(&negative);
        negative
    }

    #[expect(clippy::cast_possible_truncation, reason = "a graphics chip counts in f32")]
    fn drawn(&self, edit: &elea_protocol::PhotoEdit, adjustments: &Adjustments, is_fine: bool) -> Drawing {
        let room = Arc::clone(&lock(&self.negative).room);
        let picture = room.picture();
        let framing = Framing::of(edit, (picture.width, picture.height));
        let Grain { amount, size, roughness } = adjustments.grain;
        Drawing {
            development: (&self.library.development(&room, Base::Picture, adjustments, &[], is_fine)).into(),
            corners: corners(&adjustments.vignette, framing.width, framing.height),
            framing,
            grain: (amount > 0.0).then_some(GrainShape { size, roughness }),
            grain_amount: (amount / MAX_AMOUNT) as f32,
            needs_negative: room.amounts() != self.amounts(),
            refinement: Refinement::of(self.amounts()),
        }
    }
}

#[cfg(test)]
mod tests {
    use elea_protocol::PhotoEdit;
    use serde_json::{Value, json};

    use super::*;

    fn lock_with(further: &Value) -> Option<EditLock> {
        let mut edit = json!(PhotoEdit::none());
        for (name, field) in further.as_object().into_iter().flatten() {
            edit[name] = field.clone();
        }
        lock_of(&Settings::of(edit).expect("settings"))
    }

    #[test]
    fn what_is_drawn_exactly_opens() {
        let detail = json!({ "evenLight": 50, "texture": 20, "clarity": 20, "dehaze": 20, "sharpness": { "amount": 30 }, "noise": 30 });
        let finish = json!({ "vignette": { "amount": -30 }, "grain": { "amount": 40 } });
        let crop = json!({ "left": 0.1, "top": 0.1, "width": 0.5, "height": 0.5 });
        for further in [
            json!({ "crop": crop, "quarterTurns": 1, "mirrored": true, "straighten": 3 }),
            json!({ "adjustments": { "exposure": 1, "temperature": 10 } }),
            json!({ "adjustments": detail }),
            json!({ "adjustments": finish }),
        ] {
            assert_eq!(lock_with(&further), None, "{further}");
        }
    }

    /// A mask of what the server found in the photo.
    fn found(kind: &str) -> Value {
        json!({ "subject": { "map": "0a".repeat(32), "kind": kind }, "adjustments": { "exposure": -1 } })
    }

    #[test]
    fn what_this_app_cannot_draw_yet_stays_locked() {
        let light = json!({ "exposure": -1 });
        for further in [
            json!({ "masks": [{ "gradient": { "from": [0, 0], "to": [0, 1] }, "adjustments": light }] }),
            json!({ "masks": [{ "subject": { "map": "0a".repeat(32) }, "adjustments": light }] }),
            json!({ "masks": [found("sky")] }),
            json!({ "masks": [found("person")] }),
            json!({ "masks": [found("everyone")] }),
            json!({ "retouch": [{ "radius": 0.01, "pieces": [{ "points": [[0.5, 0.5]], "from": [0.1, 0] }] }] }),
            json!({ "eyes": [{ "at": [0.5, 0.5], "radius": 0.01, "least": 2 }] }),
            json!({ "raw": elea_protocol::RAW_PROCESS, "adjustments": { "exposure": 1, "process": 2 } }),
        ] {
            assert_eq!(lock_with(&further), Some(EditLock::NotYet), "{further}");
        }
    }

    #[test]
    fn what_a_later_version_made_says_so() {
        for further in [
            json!({ "lens": 3 }),
            json!({ "adjustments": { "haze": 3 } }),
            json!({ "adjustments": { "contrast": { "low": 5 } } }),
            json!({ "crop": { "points": [] } }),
            json!({ "raw": elea_protocol::RAW_PROCESS + 1 }),
            json!({ "masks": [{ "aura": 1, "adjustments": { "exposure": 1 } }] }),
            json!({ "masks": [found("moon")] }),
        ] {
            assert_eq!(lock_with(&further), Some(EditLock::Later), "{further}");
        }
    }
}
