//! The states a photo went through in the editor, as they are kept with a saved edit: each as a JSON merge patch
//! (RFC 7386) of the one before, as a slider changes one number among many. Of a list of objects, as masks and their
//! strokes are, such a patch is an object with those by their index; one that is null ends the list.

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
    let (before, after) = match (before, after) {
        (Value::Object(before), Value::Object(after)) => (before, after),
        (Value::Array(before), Value::Array(after))
            if !before.is_empty() && before.iter().chain(after).all(Value::is_object) =>
        {
            return Value::Object(changed_items(before, after));
        }
        _ => return after.clone(),
    };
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

fn changed_items(before: &[Value], after: &[Value]) -> Map<String, Value> {
    let mut patch = Map::new();
    for (index, item) in after.iter().enumerate() {
        match before.get(index) {
            Some(old) if old == item => {}
            Some(old) => {
                patch.insert(index.to_string(), difference(old, item));
            }
            None => {
                patch.insert(index.to_string(), item.clone());
            }
        }
    }
    if after.len() < before.len() {
        patch.insert(after.len().to_string(), Value::Null);
    }
    patch
}

fn patched_items(mut items: Vec<Value>, patch: Map<String, Value>) -> Vec<Value> {
    let mut patch: Vec<_> =
        patch.into_iter().filter_map(|(index, item)| Some((index.parse::<usize>().ok()?, item))).collect();
    patch.sort_unstable_by_key(|(index, _)| *index);
    for (index, item) in patch {
        if item.is_null() {
            items.truncate(index);
        } else if let Some(old) = items.get_mut(index) {
            *old = patched(old.take(), item);
        } else {
            items.push(item);
        }
    }
    items
}

fn patched(target: Value, patch: Value) -> Value {
    let Value::Object(patch) = patch else { return patch };
    let mut target = match target {
        Value::Object(target) => target,
        Value::Array(items) => return Value::Array(patched_items(items, patch)),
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

    fn masked(masks: Value) -> EditStep {
        let masks = serde_json::from_value(masks).expect("masks");
        EditStep { edit: PhotoEdit { masks: Some(masks), ..PhotoEdit::none() }, style: None, name: None }
    }

    #[test]
    fn masks_and_strokes_are_kept_by_their_places() {
        let shape = |exposure: f64| json!({"gradient": {"from": [0.0, 0.5], "to": [0.0, 1.0]}, "adjustments": {"exposure": exposure}});
        let stroke = |x: f64| json!({"radius": 0.1, "softness": 50.0, "points": [[x, 0.2], [x, 0.4]]});
        let painted = |strokes: Vec<Value>| json!({"strokes": strokes, "adjustments": {"tint": 5.0}});
        let part = |inverted: bool, x: f64| json!({"subtracts": true, "inverted": inverted, "strokes": [stroke(x)]});
        let combined = |parts: Vec<Value>| json!({"strokes": [stroke(0.1)], "parts": parts});
        let steps = vec![
            step(json!({}), None),
            masked(json!([shape(1.0)])),
            masked(json!([shape(1.5)])),
            masked(json!([shape(1.5), painted(vec![stroke(0.1)])])),
            masked(json!([shape(1.5), painted(vec![stroke(0.1), stroke(0.2)])])),
            masked(json!([shape(1.5), painted(vec![stroke(0.1), stroke(0.2), stroke(0.3)])])),
            masked(json!([shape(1.5), painted(vec![stroke(0.1)])])),
            masked(json!([painted(vec![stroke(0.1)])])),
            masked(json!([painted(vec![stroke(0.1)]), shape(2.0), shape(3.0), shape(4.0)])),
            masked(json!([shape(2.0)])),
            step(json!({}), None),
            masked(json!([combined(vec![part(false, 0.1)])])),
            masked(json!([combined(vec![part(false, 0.1), part(true, 0.2)])])),
            masked(json!([combined(vec![part(false, 0.1), part(true, 0.3)])])),
            masked(json!([combined(vec![part(false, 0.1)])])),
        ];

        let packed = pack(&steps).expect("packed");

        assert_eq!(unpack(&packed).expect("unpacked"), steps);
        let stored: Value = serde_json::from_str(&packed).expect("JSON");
        assert_eq!(stored[2], json!({"edit": {"masks": {"0": {"adjustments": {"exposure": 1.5}}}}}));
        assert_eq!(stored[4], json!({"edit": {"masks": {"1": {"strokes": {"1": stroke(0.2)}}}}}));
        assert_eq!(stored[6], json!({"edit": {"masks": {"1": {"strokes": {"1": null}}}}}));
        assert_eq!(stored[10], json!({"edit": {"masks": null}}));
        assert_eq!(
            stored[13],
            json!({"edit": {"masks": {"0": {"parts": {"1": {"strokes": {"0": {"points": [[0.3, 0.2], [0.3, 0.4]]}}}}}}}})
        );
        assert_eq!(stored[14], json!({"edit": {"masks": {"0": {"parts": {"1": null}}}}}));
    }

    #[test]
    fn of_a_spot_only_the_piece_is_kept_that_changed() {
        let piece = |from: f64, to: f64, down: f64| json!({"points": [[from, 0.2], [to, 0.2]], "from": [0.0, down]});
        let dust = json!({"radius": 0.01, "pieces": [{"points": [[0.5, 0.5]], "from": [0.1, 0.0]}]});
        let cable = |second: f64| json!({"radius": 0.01, "pieces": [piece(0.1, 0.4, 0.1), piece(0.4, 0.9, second)]});
        let copied = |mut spot: Value| {
            spot["copies"] = json!(true);
            spot
        };
        let retouched = |spots: Value| {
            let retouch = serde_json::from_value(spots).expect("spots");
            EditStep { edit: PhotoEdit { retouch: Some(retouch), ..PhotoEdit::none() }, style: None, name: None }
        };
        let steps = vec![
            step(json!({}), None),
            retouched(json!([dust])),
            retouched(json!([dust, cable(0.1)])),
            retouched(json!([dust, cable(0.2)])),
            retouched(json!([dust, copied(cable(0.2))])),
            retouched(json!([cable(0.2)])),
            retouched(json!([dust, dust, dust])),
            step(json!({}), None),
        ];

        let packed = pack(&steps).expect("packed");

        assert_eq!(unpack(&packed).expect("unpacked"), steps);
        let stored: Value = serde_json::from_str(&packed).expect("JSON");
        assert_eq!(stored[2], json!({"edit": {"retouch": {"1": cable(0.1)}}}));
        assert_eq!(stored[3], json!({"edit": {"retouch": {"1": {"pieces": {"1": {"from": [0.0, 0.2]}}}}}}));
        assert_eq!(stored[4], json!({"edit": {"retouch": {"1": {"copies": true}}}}));
        assert_eq!(stored[7], json!({"edit": {"retouch": null}}));
    }

    #[test]
    fn of_eyes_only_those_are_kept_that_changed() {
        let eye = |x: f64| json!({"at": [x, 0.3], "radius": 0.01, "least": 2.0});
        let dark = |eyes: Value| {
            let eyes = serde_json::from_value(eyes).expect("eyes");
            EditStep { edit: PhotoEdit { eyes: Some(eyes), ..PhotoEdit::none() }, style: None, name: None }
        };
        let steps = vec![dark(json!([eye(0.4)])), dark(json!([eye(0.4), eye(0.5)])), step(json!({}), None)];

        let packed = pack(&steps).expect("packed");

        assert_eq!(unpack(&packed).expect("unpacked"), steps);
        let stored: Value = serde_json::from_str(&packed).expect("JSON");
        assert_eq!(stored[1], json!({"edit": {"eyes": {"1": eye(0.5)}}}));
        assert_eq!(stored[2], json!({"edit": {"eyes": null}}));
    }

    #[test]
    fn lists_that_were_kept_whole_are_still_read() {
        let mut first = serde_json::to_value(PhotoEdit::none()).expect("JSON");
        first["adjustments"] = json!({"curves": {"master": [{"x": 0, "y": 1}, {"x": 9, "y": 255}]}});
        let curve = json!([{"x": 0, "y": 5}, {"x": 20, "y": 30}, {"x": 255, "y": 255}]);
        let packed = json!([{"edit": first}, {"edit": {"adjustments": {"curves": {"master": curve}}}}]).to_string();
        let steps = unpack(&packed).expect("unpacked");
        assert_eq!(steps[1], step(json!({"curves": {"master": curve}}), None));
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
