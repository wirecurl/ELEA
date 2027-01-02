//! What a photo went through: the steps in the editor, which Kotlin keeps, and the edits the server has saved.

use elea_color::MissingSubject;
use elea_editing::masks::{Joining, MaskKind, MaskName};
use elea_editing::{EditorStep, Phrase, Settings, Stage, StyleWords, Subjects, Version, Words, steps_of, words_of};
use elea_protocol::{CropArea, EditStyle, Mask, Perspective, PhotoEdit};
use jni::Env;
use jni::objects::{JByteArray, JString};
use jni::sys::{jboolean, jint, jlong};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::colour::{SETTINGS, read, text, written};
use crate::export::exported;
use crate::held::Held;
use crate::looks::{SUBJECTS, tile_lut};
use crate::retouch::Retouch;
use crate::{Error, Rows};

static HISTORIES: Held<Vec<Version>> = Held::new();

/// A state of a photo as Kotlin has it: an edit without light and colour in the JSON of the server, and those as in
/// [`crate::colour`].
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sent {
    geometry: String,
    colour: String,
    #[serde(default)]
    masks: Vec<Mask>,
    #[serde(default)]
    retouch: Retouch,
    is_known: bool,
}

impl Sent {
    fn of(stage: &Stage) -> Self {
        let geometry = stage.geometry();
        let PhotoEdit { mirrored, quarter_turns, straighten, crop, .. } = geometry;
        let CropArea { left, top, width, height } = crop;
        let geometry = json!({
            "mirrored": mirrored,
            "quarterTurns": quarter_turns,
            "straighten": straighten,
            "crop": { "left": left, "top": top, "width": width, "height": height },
            "perspective": geometry.tilt().unwrap_or_default(),
        });
        Self {
            geometry: geometry.to_string(),
            colour: written(stage.colour()),
            masks: stage.masks().to_vec(),
            retouch: Retouch { spots: stage.retouching().spots.clone(), eyes: stage.retouching().eyes.clone() },
            is_known: stage.is_known,
        }
    }

    fn stage(&self) -> Result<Stage, Error> {
        let geometry = serde_json::from_str(&self.geometry).map_err(|_| Error::Edit)?;
        let stage = Stage::new(geometry, read(&self.colour));
        let mut stage = stage.with_masks(self.masks.clone()).with_retouching(self.retouch.clone().into());
        stage.is_known = self.is_known;
        Ok(stage)
    }
}

/// What a photo shows as the store of the phone has it: an edit in the JSON of the server with its style in it.
#[derive(Deserialize)]
struct State {
    #[serde(flatten)]
    edit: PhotoEdit,
    style: Option<EditStyle>,
}

fn read_state(env: &Env, sent: &JString) -> Result<State, Error> {
    serde_json::from_str(&text(env, sent)?).map_err(|_| Error::Edit)
}

fn read_stage(env: &Env, sent: &JString) -> Result<Stage, Error> {
    serde_json::from_str::<Sent>(&text(env, sent)?).map_err(|_| Error::Edit)?.stage()
}

fn read_stages(env: &Env, sent: &JString) -> Result<Vec<Stage>, Error> {
    let sent: Vec<Sent> = serde_json::from_str(&text(env, sent)?).map_err(|_| Error::Edit)?;
    sent.iter().map(Sent::stage).collect()
}

fn styled(StyleWords { preset, look, is_imported, is_correction, strength, exact }: &StyleWords) -> Value {
    json!({
        "preset": preset,
        "look": look,
        "isImported": is_imported,
        "isCorrection": is_correction,
        "strength": strength,
        "isExact": exact,
    })
}

fn named(MaskName { kind, number }: &MaskName) -> Value {
    json!({ "kind": kind_name(*kind), "number": number })
}

fn kind_name(kind: MaskKind) -> &'static str {
    match kind {
        MaskKind::Gradient => "GRADIENT",
        MaskKind::Circle => "CIRCLE",
        MaskKind::Brush => "BRUSH",
        MaskKind::Subject => "SUBJECT",
        MaskKind::Background => "BACKGROUND",
        MaskKind::Sky => "SKY",
        MaskKind::AroundSky => "AROUND_SKY",
        MaskKind::Person => "PERSON",
        MaskKind::AroundPerson => "AROUND_PERSON",
        MaskKind::Everyone => "EVERYONE",
        MaskKind::AroundEveryone => "AROUND_EVERYONE",
    }
}

fn joining_name(joining: Joining) -> &'static str {
    match joining {
        Joining::Add => "ADD",
        Joining::Subtract => "SUBTRACT",
        Joining::Within => "WITHIN",
    }
}

/// As `elea.engine.Phrase`.
fn phrase(phrase: &Phrase) -> Value {
    let plain = |name: &str| json!({ "type": name });
    match phrase {
        Phrase::Nothing => plain("nothing"),
        Phrase::Unknown => plain("unknown"),
        Phrase::Reset => plain("reset"),
        Phrase::Undone => plain("undone"),
        Phrase::TakenOver => plain("takenOver"),
        Phrase::Copied => plain("copied"),
        Phrase::CopiedStyle(style) => json!({ "type": "copied", "style": styled(style) }),
        Phrase::Back(moment) => json!({ "type": "back", "moment": moment }),
        Phrase::Mirrored => plain("mirrored"),
        Phrase::Turned => plain("turned"),
        Phrase::Straightened(degrees) => json!({ "type": "straightened", "degrees": degrees }),
        Phrase::StraightenedNot => plain("straightenedNot"),
        Phrase::Perspective(Perspective { vertical, horizontal }) => {
            json!({ "type": "perspective", "vertical": vertical, "horizontal": horizontal })
        }
        Phrase::PerspectiveNot => plain("perspectiveNot"),
        Phrase::Cropped => plain("cropped"),
        Phrase::CroppedTo(width, height) => json!({ "type": "croppedTo", "width": width, "height": height }),
        Phrase::CroppedNot => plain("croppedNot"),
        Phrase::Style(style) => json!({ "type": "styled", "style": styled(style) }),
        Phrase::Preset(name) => json!({ "type": "preset", "name": name }),
        Phrase::StyleRemoved => plain("styleRemoved"),
        Phrase::Amount(setting, value) => {
            let number = SETTINGS.iter().position(|counted| counted == setting);
            json!({ "type": "amount", "setting": number, "value": value })
        }
        Phrase::Curve => plain("curve"),
        Phrase::Ranges => plain("ranges"),
        Phrase::Grading => plain("grading"),
        Phrase::MaskAdded(name) => json!({ "type": "maskAdded", "mask": named(name) }),
        Phrase::MaskRemoved(name) => json!({ "type": "maskRemoved", "mask": named(name) }),
        Phrase::MaskAmount(name, setting, value) => {
            let number = SETTINGS.iter().position(|counted| counted == setting);
            json!({ "type": "maskAmount", "mask": named(name), "setting": number, "value": value })
        }
        Phrase::MaskChanged(name) => json!({ "type": "maskChanged", "mask": named(name) }),
        Phrase::ShapeAdded(name, joining, kind) => {
            let (joining, shape) = (joining_name(*joining), kind_name(*kind));
            json!({ "type": "shapeAdded", "mask": named(name), "joining": joining, "shape": shape })
        }
        Phrase::ShapeRemoved(name, kind) => {
            json!({ "type": "shapeRemoved", "mask": named(name), "shape": kind_name(*kind) })
        }
        Phrase::Improved(kind, improvement, strength) => {
            let of = kind_name(*kind);
            json!({ "type": "improved", "of": of, "improvement": improvement, "strength": strength })
        }
        Phrase::ImprovementRemoved(kind, improvement) => {
            json!({ "type": "improvementRemoved", "of": kind_name(*kind), "improvement": improvement })
        }
        Phrase::SpotsAdded(count) => json!({ "type": "spotsAdded", "count": count }),
        Phrase::SpotsRemoved(count) => json!({ "type": "spotsRemoved", "count": count }),
        Phrase::SpotChanged => plain("spotChanged"),
        Phrase::EyesAdded(count) => json!({ "type": "eyesAdded", "count": count }),
        Phrase::EyesRemoved(count) => json!({ "type": "eyesRemoved", "count": count }),
        Phrase::EyeChanged => plain("eyeChanged"),
    }
}

fn told(Words { phrases, more }: &Words) -> Value {
    json!({ "phrases": phrases.iter().map(phrase).collect::<Vec<_>>(), "more": more })
}

/// As the server takes it.
fn step(EditorStep { edit, preset }: &EditorStep) -> Value {
    let (edit, style) = Settings::to_send(edit.as_ref());
    let edit = Settings::telling_masks(Settings::with_perspective(edit));
    let edit = Settings::telling_light(Settings::telling_eyes(Settings::telling_spots(edit)));
    json!({ "edit": edit, "style": style, "name": preset })
}

exported! { "elea.engine.Native"
    /// What each of some states of a photo changed in the one before.
    fn words<'local>(env, stages: JString<'local>, width: jint, height: jint) -> JString<'local> {
        let size = Rows::new(0..height, width, height)?.full;
        let words: Vec<_> = words_of(&read_stages(env, &stages)?, size).iter().map(told).collect();
        Ok(env.new_string(json!(words).to_string())?)
    }

    /// What the server is told of how a photo came to be the state `at` that place of those since it was opened.
    fn steps<'local>(env, stages: JString<'local>, at: jint) -> JString<'local> {
        let at = usize::try_from(at).map_err(|_| Error::Edit)?;
        let steps: Vec<_> = steps_of(&read_stages(env, &stages)?, at, None).iter().map(step).collect();
        Ok(env.new_string(json!(steps).to_string())?)
    }

    /// Keeps the saved edits of a photo, in the JSON of the server.
    fn history<'local>(env, history: JString<'local>, width: jint, height: jint) -> jlong {
        let size = Rows::new(0..height, width, height)?.full;
        let history: Value = serde_json::from_str(&text(env, &history)?).map_err(|_| Error::History)?;
        let entries = history.get("entries").and_then(Value::as_array).ok_or(Error::History)?;
        Ok(HISTORIES.keep(elea_editing::versions(entries, size, Subjects::All)))
    }

    fn close_history<'local>(_env, history: jlong) -> () {
        HISTORIES.close(history);
        Ok(())
    }

    /// The saved edits, the oldest first, without the states they led to.
    fn versions<'local>(env, history: jlong) -> JString<'local> {
        let version = |version: &Version| {
            let step = |(words, stage): &(Words, Stage)| json!({ "words": told(words), "isKnown": stage.is_known });
            json!({
                "id": version.id,
                "words": told(&version.words),
                "isKnown": version.stage.is_known,
                "author": version.author,
                "createdAt": version.created_at,
                "isUndone": version.undone,
                "name": version.name,
                "steps": version.steps.iter().map(step).collect::<Vec<_>>(),
            })
        };
        let versions: Vec<_> = HISTORIES.get(history)?.iter().map(version).collect();
        Ok(env.new_string(json!(versions).to_string())?)
    }

    /// The state that a saved edit led to, or, for one from 0 on, that `step` on the way to it.
    fn stage<'local>(env, history: jlong, version: jint, step: jint) -> JString<'local> {
        let history = HISTORIES.get(history)?;
        let version = usize::try_from(version).ok().and_then(|index| history.get(index)).ok_or(Error::History)?;
        let stage = match usize::try_from(step) {
            Ok(step) => version.steps.get(step).map(|(_, stage)| stage).ok_or(Error::History)?,
            Err(_) => &version.stage,
        };
        Ok(env.new_string(json!(Sent::of(stage)).to_string())?)
    }

    /// Whether the photo shows the same in both states, by the same style.
    fn is_same_stage<'local>(env, one: JString<'local>, other: JString<'local>) -> jboolean {
        Ok(read_stage(env, &one)?.is_same(&read_stage(env, &other)?))
    }

    /// Whether a photo shows alike and with the same style in both, as the server compares its versions.
    fn is_same_state<'local>(env, one: JString<'local>, other: JString<'local>) -> jboolean {
        let (one, other) = (read_state(env, &one)?, read_state(env, &other)?);
        Ok(one.edit.is_same_state(one.style.as_ref(), &other.edit, other.style.as_ref()))
    }

    /// What only a later version knows of a state of a photo, whatever else is in it; null for nothing.
    fn unknown_of<'local>(env, state: JString<'local>) -> JString<'local> {
        let state: Settings = serde_json::from_str(&text(env, &state)?).map_err(|_| Error::Edit)?;
        match state.unknown(Subjects::All) {
            Some(unknown) => Ok(env.new_string(unknown.to_string())?),
            None => Ok(JString::null()),
        }
    }

    /// The middle of the photo in a state it was in, as a square.
    fn stage_tile<'local>(env, subject: jlong, stage: JString<'local>, side: jint, table: jlong) -> JByteArray<'local> {
        let side = u32::try_from(side).map_err(|_| Error::Rows)?;
        let stage = read_stage(env, &stage)?;
        let subject = SUBJECTS.get(subject)?;
        // It would be drawn without the mask.
        if Mask::subjects_of(stage.masks()).iter().any(|found| !subject.room.knows_subject(&found.map)) {
            return Err(MissingSubject.into());
        }
        let tile = stage.tile(&subject.room, side, |adjustments| tile_lut(adjustments, table));
        let tile = tile.map_err(|_| Error::Rows)?;
        Ok(env.byte_array_from_slice(&tile.pixels)?)
    }
}
