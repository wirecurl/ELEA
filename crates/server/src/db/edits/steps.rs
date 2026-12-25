//! The states a photo went through in the editor, as they are kept with a saved edit: each as a JSON merge patch
//! (RFC 7386) of the one before, as a slider changes one number among many.

use elea_protocol::{EditStep, EditStyle, PhotoEdit};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Serialize, Deserialize)]
struct Stored {
    /// What differs from the step before; the first step is whole.
    edit: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// The style as `style`, null once there is none any more; nothing where it stays.
    #[serde(flatten)]
    style: Map<String, Value>,
}

/// The style of a step in a map of its own, so that taking it away is a difference, too.
fn with_style(step: &EditStep) -> serde_json::Result<Value> {
    let mut map = Map::new();
    if let Some(style) = &step.style {
        map.insert("style".to_owned(), serde_json::to_value(style)?);
    }
    Ok(Value::Object(map))
}

pub fn pack(steps: &[EditStep]) -> serde_json::Result<String> {
    let mut before = (Value::Null, Value::Object(Map::new()));
    let mut stored = Vec::with_capacity(steps.len());
    for step in steps {
        let now = (serde_json::to_value(&step.edit)?, with_style(step)?);
        let style = match difference(&before.1, &now.1) {
            Value::Object(patch) => patch,
            _ => Map::new(),
        };
        stored.push(Stored { edit: difference(&before.0, &now.0), name: step.name.clone(), style });
        before = now;
    }
    serde_json::to_string(&stored)
}

pub fn unpack(text: &str) -> serde_json::Result<Vec<EditStep>> {
    let (mut state, mut style) = (Value::Null, Value::Null);
    let stored: Vec<Stored> = serde_json::from_str(text)?;
    stored
        .into_iter()
        .map(|Stored { edit, name, style: patch }| {
            state = patched(std::mem::take(&mut state), edit);
            style = patched(std::mem::take(&mut style), Value::Object(patch));
            Ok(EditStep {
                edit: serde_json::from_value::<PhotoEdit>(state.clone())?,
                style: style
                    .get("style")
                    .map(|style| serde_json::from_value::<EditStyle>(style.clone()))
                    .transpose()?,
                name,
            })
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
    use elea_protocol::Adjustments;
    use serde_json::json;

    use super::*;

    fn step(adjustments: Value, name: Option<&str>) -> EditStep {
        let adjustments = serde_json::from_value(adjustments).expect("adjustments");
        EditStep { edit: PhotoEdit { adjustments, ..PhotoEdit::none() }, style: None, name: name.map(str::to_owned) }
    }

    #[test]
    fn a_style_is_kept_as_what_it_changes_and_so_is_its_end() {
        let styled = |strength: f64, name: Option<&str>| EditStep {
            style: Some(EditStyle {
                adjustments: Adjustments::default(),
                name: name.map(str::to_owned),
                exact: false,
                strength,
                own: Adjustments { exposure: 1.0, ..Adjustments::default() },
                fitted: Adjustments { exposure: 2.0, ..Adjustments::default() },
            }),
            ..step(json!({ "exposure": 1.0 + strength / 100.0 }), name)
        };
        let steps = [
            step(json!({ "exposure": 1.0 }), None),
            styled(100.0, Some("Warm")),
            styled(50.0, Some("Warm")),
            styled(50.0, None),
            step(json!({ "exposure": 1.0 }), None),
        ];

        let packed = pack(&steps).expect("packed");

        assert_eq!(unpack(&packed).expect("unpacked"), steps);
        let stored: Value = serde_json::from_str(&packed).expect("JSON");
        assert_eq!(
            stored[2],
            json!({ "edit": { "adjustments": { "exposure": 1.5 } }, "name": "Warm", "style": { "strength": 50.0 } })
        );
        assert_eq!(stored[3], json!({ "edit": {}, "style": { "name": null } }));
        assert_eq!(stored[4]["style"], Value::Null);
        let before_styles = r#"[{"edit": {"quarterTurns": 1, "mirrored": false, "straighten": 0.0, "crop": {"left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0}}}, {"edit": {"quarterTurns": 2}, "name": "x"}]"#;
        assert!(unpack(before_styles).expect("unpacked").iter().all(|step| step.style.is_none()));
    }

    #[test]
    fn steps_are_kept_as_what_they_change() {
        let curve = json!([{"x": 0, "y": 10}, {"x": 255, "y": 255}]);
        let mut turned = step(json!({}), None);
        turned.edit.quarter_turns = 1;
        let steps = vec![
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
