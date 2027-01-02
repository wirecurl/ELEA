use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use elea_editing::{Retouching, SensorLight};
use elea_library::{
    Amounts, Base, Darkroom, Editor, Error, ErrorKind, FoundPersons, FoundSubject, Library, LightBehind, MaskSubject,
    Settings, WideRoom,
};
use elea_protocol::{Adjustments, Grain, MAX_AMOUNT, Mask, PhotoEdit};

use super::Edited;
use super::close_up::{Refinement, Retouch};
use super::looks::Seated;
use super::negative::{Corners, Development, Framing, Negative, corners, grain};
use crate::{Engine, Problem};

/// Why a photo cannot be edited here now. It shows as the server draws it, and its edit can still be reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum EditLock {
    /// A later version of the app made the edit.
    Later,
    /// The look of the edit is not kept here and cannot be fetched now.
    LookAway,
    /// The same for the light on the sensor that the edit starts from.
    LightAway,
    /// The same for where the subject, the sky or a person of a mask is in the photo.
    MapAway,
    /// The server has that no more.
    MapGone,
}

/// What comes of opening a photo to edit it.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Opening {
    Ready {
        editor: Arc<PhotoEditor>,
    },
    Locked {
        lock: EditLock,
    },
    /// The server is making the light that the edit starts from: it can be asked for again in a moment.
    Making,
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
    /// [Which light](Negative::sensor) the development is for.
    pub sensor: u32,
    /// Whether the edit asks for another sharpness or noise reduction than the negative last given has.
    pub needs_negative: bool,
    /// The same of its spots and eyes.
    pub needs_retouch: bool,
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

/// The light on the sensor behind a photo with a RAW, from which its edits can start.
#[derive(Debug, uniffi::Object)]
pub struct Light(SensorLight);

/// What comes of asking for that.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum LightSearch {
    /// For [`PhotoEditor::start_from`].
    Found { light: Arc<Light> },
    /// The server is making it: it can be asked for again in a moment.
    Making,
    /// The editor has it already, or there is none.
    Done,
    /// No edit can start from it, which calls for [`PhotoEditor::leave_light`].
    Refused,
    /// The server could not say.
    Unknown,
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
    /// What the server found in the photo since it was opened.
    pub(super) found: Mutex<Vec<MaskSubject>>,
    /// The same of its persons; `None` while that is not known.
    pub(super) persons: Mutex<Option<FoundPersons>>,
    /// Whom the user chose last to improve, or whom an improvement was of.
    pub(super) held: Mutex<Option<MaskSubject>>,
}

/// A photo that is being edited as it was at some moment, with all its steps.
#[derive(Debug, uniffi::Object)]
pub struct EditMoment(Editor);

/// The one place that decides what opens here: only what comes out of a [`Drawing`] as the server draws it.
fn lock_of(edit: &Settings) -> Option<EditLock> {
    (!edit.is_all_known()).then_some(EditLock::Later)
}

/// What the photo is locked for if it is the map of a mask that it does not open without.
fn without_map(error: &Error) -> Option<Opening> {
    let lock = match error.kind() {
        ErrorKind::SubjectNotKept => EditLock::MapAway,
        ErrorKind::SubjectGone => EditLock::MapGone,
        _ => return None,
    };
    Some(Opening::Locked { lock })
}

pub(super) fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change of what is held is complete by itself.
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

#[uniffi::export]
impl Engine {
    /// Opens a photo to be edited, or says why it does not open here.
    pub fn open_editor(&self, key: i64) -> Result<Opening, Problem> {
        let opened = loop {
            let edit = self.ask(|library| library.shown_state(key))?;
            if let Some(lock) = edit.as_ref().and_then(lock_of) {
                return Ok(Opening::Locked { lock });
            }
            let opened = self.ask(|library| {
                let opened = library.editor(key).and_then(|editor| Ok((editor, library.darkroom(key)?)));
                opened.map(Ok).or_else(|error| without_map(&error).map(Err).ok_or(error))
            });
            let opened = opened.map(|opened| opened.and_then(|(editor, room)| self.lit(key, editor, room)));
            // Pictures may have been fetched for that, and another device may have edited the photo in the meantime.
            if self.ask(|library| library.shown_state(key))? == edit {
                break opened?;
            }
        };
        let (editor, room) = match opened {
            Ok(opened) => opened,
            Err(instead) => return Ok(instead),
        };
        if !self.library.development(&room, editor.base(), editor.adjustments(), editor.masks(), false).complete {
            return Ok(Opening::Locked { lock: EditLock::LookAway });
        }
        let sensor = u32::from(room.light().is_some());
        let negative = Arc::new(Negative { sensor, room: Arc::new(room) });
        let library = Arc::clone(&self.library);
        let (editor, negative) = (Mutex::new(editor), Mutex::new(negative));
        let editor = PhotoEditor {
            library,
            key,
            editor,
            negative,
            making: Mutex::default(),
            seated: Mutex::default(),
            found: Mutex::default(),
            persons: Mutex::default(),
            held: Mutex::default(),
        };
        Ok(Opening::Ready { editor: Arc::new(editor) })
    }
}

impl Engine {
    /// With the light behind the photo if that is here or the edit starts from it, or what comes of opening the photo
    /// without.
    fn lit(&self, key: i64, mut editor: Editor, room: Darkroom) -> Result<(Editor, Darkroom), Opening> {
        let light = match self.library.kept_light(key) {
            Some(light) => LightBehind::Ready(light),
            None if editor.base() == Base::Picture => return Ok((editor, room)),
            None => self.library.light_behind(key, false),
        };
        match light {
            LightBehind::Ready(light) => {
                editor.start_from_light();
                Ok((editor, room.lit(Some(light))))
            }
            LightBehind::Refused => {
                editor.leave_light();
                Ok((editor, room))
            }
            LightBehind::Making => Err(Opening::Making),
            LightBehind::Same | LightBehind::Unknown => Err(Opening::Locked { lock: EditLock::LightAway }),
        }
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
            has_colour: !editor.adjustments().is_neutral()
                || editor.masks().iter().any(|mask| !mask.adjustments.is_neutral()),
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

    /// The photo with the spots, the eyes, the sharpness and the noise reduction of the edit. Takes a while when those have
    /// changed.
    pub fn negative(&self) -> Arc<Negative> {
        let _making = lock(&self.making);
        let (retouching, amounts) = self.groundwork();
        let held = Arc::clone(&lock(&self.negative));
        if held.room.amounts() == amounts && *held.room.retouching() == retouching {
            return held;
        }
        self.hold(held.room.redone(&retouching, amounts), Some(held.sensor))
    }

    /// The spots and eyes of the edit as it is now.
    pub fn retouch(&self) -> Arc<Retouch> {
        Arc::new(Retouch(lock(&self.editor).retouching().clone()))
    }

    /// Fetches the photo in all the colours the server draws from, if they are not here yet.
    pub fn widen(&self) -> Widening {
        if lock(&self.negative).is_wide() {
            return Widening::Done;
        }
        match self.library.wide_room(self.key) {
            WideRoom::Ready(room) => {
                let _making = lock(&self.making);
                room.learn_subjects_of(&lock(&self.negative).room);
                let (retouching, amounts) = self.groundwork();
                self.hold(room.redone(&retouching, amounts), None);
                Widening::Widened
            }
            WideRoom::Making => Widening::Making,
            WideRoom::None => Widening::Done,
        }
    }

    /// Asks the server for the light on the sensor behind the photo. Blocks.
    pub fn search_light(&self) -> LightSearch {
        let is_held = lock(&self.negative).room.light().is_some();
        match self.library.light_behind(self.key, is_held) {
            LightBehind::Ready(light) => LightSearch::Found { light: Arc::new(Light(light)) },
            LightBehind::Making => LightSearch::Making,
            LightBehind::Same => LightSearch::Done,
            LightBehind::Refused => LightSearch::Refused,
            LightBehind::Unknown => LightSearch::Unknown,
        }
    }

    /// Has the edit start from this light where it asks for other light than the picture has, in one step that looks alike
    /// if it did so already. Nothing may be dragged meanwhile.
    pub fn start_from(&self, light: &Light) {
        self.light(Some(light.0.clone()));
        lock(&self.editor).start_from_light();
    }

    /// Has the edit start from the picture, as close to what was done on the light as that comes. Nothing may be dragged
    /// meanwhile.
    pub fn leave_light(&self) {
        self.light(None);
        lock(&self.editor).leave_light();
    }

    /// The edit as it is now, coarsely unless `is_fine`, which takes several times as long.
    pub fn drawing(&self, is_fine: bool) -> Drawing {
        let editor = lock(&self.editor).clone();
        self.drawn(&editor.geometry(), editor.base(), editor.adjustments(), editor.masks(), is_fine)
    }

    /// What of the edit shows while the user compares: how the photo lies, without light and colour.
    pub fn plain_drawing(&self) -> Drawing {
        let edit = lock(&self.editor).geometry();
        self.drawn(&edit, Base::Picture, &Adjustments::default(), &[], true)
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
    /// What is done to the photo before its light and colour.
    fn groundwork(&self) -> (Retouching, Amounts) {
        let editor = lock(&self.editor);
        (editor.retouching().clone(), Amounts::from(editor.adjustments()))
    }

    /// Goes on with the photo of `room`, and with the light there is behind it: that of `room` if it was made when that had
    /// the number `sensor`.
    fn hold(&self, room: Darkroom, sensor: Option<u32>) -> Arc<Negative> {
        let mut held = lock(&self.negative);
        let room = if sensor == Some(held.sensor) { room } else { room.lit(held.room.light().cloned()) };
        let has_other_spots = room.retouching().spots != held.room.retouching().spots;
        let sensor = held.sensor + u32::from(room.light().is_some() && has_other_spots);
        *held = Arc::new(Negative { sensor, room: Arc::new(room) });
        Arc::clone(&held)
    }

    /// Lets masks be of what the server found.
    pub(super) fn learn(&self, found: &FoundSubject) {
        self.teach([found]);
        let mut all = lock(&self.found);
        all.retain(|known| known.kind != found.subject.kind);
        all.push(found.subject.clone());
    }

    /// Has the photo drawn with masks of this.
    pub(super) fn teach<'a>(&self, found: impl IntoIterator<Item = &'a FoundSubject>) {
        // A negative that is being made has what the last one knew.
        let _making = lock(&self.making);
        let room = Arc::clone(&lock(&self.negative).room);
        found.into_iter().for_each(|found| found.teach(&room));
    }

    fn light(&self, light: Option<SensorLight>) {
        let mut held = lock(&self.negative);
        let room = held.room.lit(light);
        *held = Arc::new(Negative { sensor: held.sensor + 1, room: Arc::new(room) });
    }

    #[expect(clippy::cast_possible_truncation, reason = "a graphics chip counts in f32")]
    fn drawn(&self, edit: &PhotoEdit, base: Base, adjustments: &Adjustments, masks: &[Mask], is_fine: bool) -> Drawing {
        let negative = Arc::clone(&lock(&self.negative));
        let (room, sensor) = (&negative.room, negative.sensor);
        let picture = room.picture();
        let framing = Framing::of(edit, (picture.width, picture.height));
        let Grain { amount, size, roughness } = adjustments.grain;
        let (retouching, amounts) = self.groundwork();
        Drawing {
            development: (&self.library.development(room, base, adjustments, masks, is_fine)).into(),
            corners: corners(&adjustments.vignette, framing.width, framing.height),
            framing,
            grain: (amount > 0.0).then_some(GrainShape { size, roughness }),
            grain_amount: (amount / MAX_AMOUNT) as f32,
            sensor,
            needs_negative: room.amounts() != amounts,
            needs_retouch: *room.retouching() != retouching,
            refinement: Refinement::of(amounts),
        }
    }
}

#[cfg(test)]
mod tests {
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
            json!({ "masks": [masked(&json!({ "gradient": { "from": [0, 0], "to": [0, 1] } }))] }),
            json!({ "masks": [masked(&json!({ "strokes": [{ "radius": 0.1, "softness": 50, "points": [[0.5, 0.5]] }] }))] }),
            json!({ "masks": [{ "subject": { "map": "0a".repeat(32) }, "adjustments": { "exposure": -1 } }] }),
            json!({ "masks": [found("sky")] }),
            json!({ "masks": [found("person")] }),
            json!({ "masks": [found("everyone")] }),
            json!({ "raw": elea_protocol::RAW_PROCESS, "adjustments": { "exposure": -1, "process": 2 } }),
            json!({ "retouch": [{ "radius": 0.01, "pieces": [{ "points": [[0.5, 0.5]], "from": [0.1, 0] }] }] }),
            json!({ "eyes": [{ "at": [0.5, 0.5], "radius": 0.01, "least": 2 }] }),
        ] {
            assert_eq!(lock_with(&further), None, "{further}");
        }
    }

    /// A mask of this shape.
    fn masked(shape: &Value) -> Value {
        let mut mask = json!({ "adjustments": { "exposure": -1 } });
        mask.as_object_mut().expect("a mask").extend(shape.as_object().expect("a shape").clone());
        mask
    }

    /// A mask of what the server found in the photo.
    fn found(kind: &str) -> Value {
        json!({ "subject": { "map": "0a".repeat(32), "kind": kind }, "adjustments": { "exposure": -1 } })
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
