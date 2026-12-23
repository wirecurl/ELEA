//! The settings of an edit as the server sent them, with whatever a later version of it added.

use elea_protocol::{Adjustments, CropArea, PhotoEdit};
use rusqlite::ToSql;
use rusqlite::types::{Assign, FromSql, FromSqlResult, ValueRef};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::changes::{from_json, to_json};

/// How far two numbers of one edit may be apart: far below a pixel, far above what adding them up another way does.
const SAME: f64 = 1e-9;

/// Never holds settings that show the file as it is: those are no edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct Settings(Map<String, Value>);

impl Settings {
    /// `None` for what is no edit, or none that shows anything else than the file.
    pub fn of(value: Value) -> Option<Self> {
        let Value::Object(fields) = value else { return None };
        let settings = Self(fields);
        let edit = settings.known()?;
        (!is_same(&edit, &PhotoEdit::none()) || !settings.others().is_empty()).then_some(settings)
    }

    /// This edit, or none, with the turn and crop of `edit` in place of its own.
    pub fn with_geometry(this: Option<&Self>, edit: &PhotoEdit) -> Option<Self> {
        Self::of(Self::to_send(this, edit))
    }

    /// As [`Self::with_geometry`], as the server takes it: also what shows the file as it is.
    pub fn to_send(this: Option<&Self>, edit: &PhotoEdit) -> Value {
        let CropArea { left, top, width, height } = edit.crop;
        let mut fields = this.map(|settings| settings.0.clone()).unwrap_or_default();
        fields.insert("mirrored".to_owned(), json!(edit.mirrored));
        fields.insert("quarterTurns".to_owned(), json!(edit.quarter_turns));
        fields.insert("straighten".to_owned(), json!(edit.straighten));
        fields.insert("crop".to_owned(), json!({ "left": left, "top": top, "width": width, "height": height }));
        Value::Object(fields)
    }

    /// This edit, or none, with its result turned clockwise by quarters.
    pub fn turned_by(this: Option<&Self>, quarters: u8) -> Option<Self> {
        Self::with_geometry(this, &Self::geometry_of(this).turned_by(quarters))
    }

    /// The turn and crop of an edit, or of none.
    pub fn geometry_of(this: Option<&Self>) -> PhotoEdit {
        this.and_then(Self::known).unwrap_or_else(PhotoEdit::none)
    }

    pub fn adjustments(&self) -> Adjustments {
        self.known().map(|edit| edit.adjustments).unwrap_or_default()
    }

    /// Whether it does something this version does not know, beyond light and colour.
    pub fn is_of_a_later_version(&self) -> bool {
        let has_crop_only = self.0.get("crop").and_then(Value::as_object).is_some_and(|crop| crop.len() == 4);
        !has_crop_only || self.others().iter().any(|(name, _)| *name != "adjustments")
    }

    /// By how many quarters the result of `from` is to be turned for that of `to`; `None` when the two differ in more.
    pub fn quarters_between(from: Option<&Self>, to: Option<&Self>) -> Option<u8> {
        if from.map(Self::others).unwrap_or_default() != to.map(Self::others).unwrap_or_default() {
            return None;
        }
        let (from, to) = (Self::geometry_of(from), Self::geometry_of(to));
        (0..4).find(|quarters| is_same(&from.clone().turned_by(*quarters), &to))
    }

    fn known(&self) -> Option<PhotoEdit> {
        serde_json::from_value(Value::Object(self.0.clone())).ok()
    }

    /// What is neither turn nor crop.
    fn others(&self) -> Vec<(&str, &Value)> {
        let is_other = |name: &str| !matches!(name, "mirrored" | "quarterTurns" | "straighten" | "crop");
        self.0.iter().filter(|(name, _)| is_other(name)).map(|(name, value)| (name.as_str(), value)).collect()
    }
}

/// Whether two edits turn and crop alike, but for rounding.
pub(super) fn is_same(one: &PhotoEdit, other: &PhotoEdit) -> bool {
    let numbers = |edit: &PhotoEdit| {
        let CropArea { left, top, width, height } = edit.crop;
        [edit.straighten, left, top, width, height]
    };
    (one.mirrored, one.quarter_turns) == (other.mirrored, other.quarter_turns)
        && numbers(one).iter().zip(numbers(other)).all(|(one, other)| (one - other).abs() < SAME)
}

impl ToSql for Settings {
    fn to_sql(&self, out: Assign<'_>) -> rusqlite::Result<()> {
        to_json(self, out)
    }
}

impl FromSql for Settings {
    fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
        from_json(value)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Settings with a crop, light a later version may have written and, if any, further fields.
    pub fn settings(further: &Value) -> Settings {
        let mut value = json!({
            "mirrored": true, "quarterTurns": 1, "straighten": 2.5,
            "crop": { "left": 0.1, "top": 0.2, "width": 0.5, "height": 0.6 },
            "adjustments": { "exposure": 0.300_000_000_000_000_04, "haze": { "amount": 12 } },
        });
        for (name, field) in further.as_object().into_iter().flatten() {
            value[name] = field.clone();
        }
        Settings::of(value).expect("an edit")
    }

    #[test]
    fn what_shows_the_file_as_it_is_is_no_edit() {
        let plain = json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0,
            "crop": { "left": 0, "top": 0, "width": 1, "height": 1 },
        });
        assert_eq!(Settings::of(plain.clone()), None);
        let mut light = plain.clone();
        light["adjustments"] = json!({ "contrast": 5.0 });
        assert!(Settings::of(light).is_some());
        let mut later = plain;
        later["perspective"] = json!(3);
        assert!(Settings::of(later).is_some());
        assert_eq!(Settings::of(json!("ready")), None);
        assert_eq!(Settings::of(json!({ "quarterTurns": 1 })), None);
    }

    #[test]
    fn turning_and_cropping_keep_what_a_later_version_wrote_to_the_last_digit() {
        let before = settings(&json!({ "perspective": 3 }));
        let text = serde_json::to_string(&before).expect("json");
        let read: Settings = serde_json::from_str(&text).expect("settings");
        assert_eq!(serde_json::to_string(&read).expect("json"), text);

        let cropped = PhotoEdit { crop: CropArea { left: 0.0, ..CropArea::WHOLE }, ..PhotoEdit::none() };
        for after in [Settings::turned_by(Some(&read), 1), Settings::with_geometry(Some(&read), &cropped)] {
            let after = after.expect("an edit");
            assert_eq!(after.0["adjustments"], before.0["adjustments"]);
            assert_eq!(after.0["perspective"], json!(3));
            assert_ne!(after, before);
        }
        assert_eq!(read.adjustments().exposure, 0.300_000_000_000_000_04);
    }

    #[test]
    fn turns_are_told_from_other_edits() {
        let edit = settings(&json!({}));
        for quarters in 0..4 {
            let turned = Settings::turned_by(Some(&edit), quarters);
            assert_eq!(Settings::quarters_between(Some(&edit), turned.as_ref()), Some(quarters));
            let plain = Settings::turned_by(None, quarters);
            assert_eq!(plain.is_none(), quarters == 0, "turned back, there is no edit");
            assert_eq!(Settings::quarters_between(None, plain.as_ref()), Some(quarters));
        }
        assert_eq!(Settings::quarters_between(Some(&edit), None), None);
        let brighter = settings(&json!({ "adjustments": { "exposure": 1 } }));
        assert_eq!(Settings::quarters_between(Some(&edit), Some(&brighter)), None);
    }

    #[test]
    fn only_what_changes_more_than_light_and_colour_is_of_a_later_version() {
        assert!(!settings(&json!({})).is_of_a_later_version());
        assert!(settings(&json!({ "perspective": 3 })).is_of_a_later_version());
        let bent = json!({ "crop": { "left": 0.1, "top": 0.2, "width": 0.5, "height": 0.6, "angle": 1 } });
        assert!(settings(&bent).is_of_a_later_version());
    }
}
