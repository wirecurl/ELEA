//! The states a photo went through in the editor, as they are kept with a saved edit: each as a JSON merge patch
//! (RFC 7386) of the one before, as a slider changes one number among many.

use elea_protocol::{EditStep, PhotoEdit};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Serialize, Deserialize)]
struct Stored {
    /// What differs from the step before; the first step is whole.
    edit: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

pub fn pack(steps: &[EditStep]) -> serde_json::Result<String> {
    let mut before = Value::Null;
    let mut stored = Vec::with_capacity(steps.len());
    for step in steps {
        let edit = serde_json::to_value(&step.edit)?;
        stored.push(Stored { edit: difference(&before, &edit), name: step.name.clone() });
        before = edit;
    }
    serde_json::to_string(&stored)
}

pub fn unpack(text: &str) -> serde_json::Result<Vec<EditStep>> {
    let mut state = Value::Null;
    let stored: Vec<Stored> = serde_json::from_str(text)?;
    stored
        .into_iter()
        .map(|Stored { edit, name }| {
            state = patched(std::mem::take(&mut state), edit);
            Ok(EditStep { edit: serde_json::from_value::<PhotoEdit>(state.clone())?, name })
        })
        .collect()
}

/// Leaves out every other step, but never the last.
pub fn thin(steps: &mut Vec<EditStep>) {
    let mut left = steps.len();
    steps.retain(|_| {
        left -= 1;
        left.is_multiple_of(2)
    });
}

/// The merge patch that makes `after` of `before`. No setting is ever null.
fn difference(before: &Value, after: &Value) -> Value {
    let (Value::Object(before), Value::Object(after)) = (before, after) else { return after.clone() };
    let mut patch = Map::new();
    for (key, value) in after {
        match before.get(key) {
            Some(old) if old == value => {}
            Some(old) => {
                patch.insert(key.clone(), difference(old, value));
            }
            None => {
                patch.insert(key.clone(), value.clone());
            }
        }
    }
    for key in before.keys().filter(|key| !after.contains_key(*key)) {
        patch.insert(key.clone(), Value::Null);
    }
    Value::Object(patch)
}

fn patched(target: Value, patch: Value) -> Value {
    let Value::Object(patch) = patch else { return patch };
    let mut target = match target {
        Value::Object(target) => target,
        _ => Map::new(),
    };
    for (key, value) in patch {
        if value.is_null() {
            target.remove(&key);
        } else {
            let old = target.remove(&key).unwrap_or(Value::Null);
            target.insert(key, patched(old, value));
        }
    }
    Value::Object(target)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn step(adjustments: Value, name: Option<&str>) -> EditStep {
        let adjustments = serde_json::from_value(adjustments).expect("adjustments");
        EditStep { edit: PhotoEdit { adjustments, ..PhotoEdit::none() }, name: name.map(str::to_owned) }
    }

    #[test]
    fn steps_are_kept_as_what_they_change() {
        let curve = json!([{"x": 0, "y": 10}, {"x": 255, "y": 255}]);
        let mut turned = step(json!({}), None);
        turned.edit.quarter_turns = 1;
        let steps = [
            step(json!({"exposure": 0.5}), None),
            step(json!({"exposure": 0.5, "ranges": {"red": {"hue": 5.0}}}), None),
            step(json!({"exposure": 0.5, "ranges": {"red": {"hue": 5.0, "luminance": 3.0}}}), None),
            step(
                json!({"contrast": 5.0, "curves": {"master": curve}, "look": {"name": "a", "strength": 50.0}}),
                Some("Warm"),
            ),
            step(json!({"contrast": 5.0, "curves": {"master": [{"x": 0, "y": 1}, {"x": 9, "y": 255}]}}), None),
            turned,
            step(json!({}), None),
        ];

        let packed = pack(&steps).expect("packed");

        assert_eq!(unpack(&packed).expect("unpacked"), steps);
        let stored: Value = serde_json::from_str(&packed).expect("JSON");
        assert_eq!(stored[2], json!({"edit": {"adjustments": {"ranges": {"red": {"luminance": 3.0}}}}}));
        assert_eq!(stored[6], json!({"edit": {"quarterTurns": 0}}));
        assert_eq!(unpack("[]").expect("none"), []);
        assert!(unpack("[{\"edit\": {}}]").is_err());
    }

    #[test]
    fn thinning_keeps_the_last_step() {
        for (count, left) in [(1, vec![0]), (2, vec![1]), (5, vec![0, 2, 4]), (6, vec![1, 3, 5])] {
            let mut steps: Vec<EditStep> = (0..count).map(|index| step(json!({}), Some(&index.to_string()))).collect();
            thin(&mut steps);
            let names: Vec<_> = steps.iter().map(|step| step.name.clone().expect("a name")).collect();
            assert_eq!(names, left.iter().map(ToString::to_string).collect::<Vec<_>>(), "{count}");
        }
    }
}
