//! Bringing the store up to date with the server, a page at a time.

use std::collections::{HashMap, HashSet};

use elea_editing::Settings;
use elea_protocol::{EditStyle, PhotoEdit, SyncPage};
use serde::Deserialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde_json::{Value, json};
use uuid::Uuid;

use super::{Client, Error, code};
use crate::changes::NamedStates;
use crate::stay::Stay;
use crate::store::Store;

/// Rows per page: few requests for a first sync of a large library, and a short transaction for each page.
pub(crate) const PAGE_ROWS: u32 = 500;

/// A page of the sync with the edits of its assets as they came, since the types leave out what a later version added.
#[derive(Debug)]
pub(crate) struct SyncedPage {
    pub rows: SyncPage,
    pub edits: HashMap<Uuid, Settings>,
    /// The versions of its photos, for the same reason.
    pub versions: HashMap<Uuid, NamedStates>,
    /// The assets of which a server from before collections does not say what they are besides their kind.
    pub untold: HashSet<Uuid>,
    /// Whether the server says of some asset what it shows.
    pub tells_contents: bool,
    /// Whether the server says of some asset which stars and keywords it has.
    pub tells_labels: bool,
}

impl SyncedPage {
    pub fn read(json: &[u8]) -> serde_json::Result<Self> {
        #[derive(Deserialize)]
        struct Page {
            assets: Vec<Asset>,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Asset {
            id: Uuid,
            edit: Option<Edit>,
            #[serde(default)]
            versions: Vec<Version>,
            taken_by_contributor: Option<bool>,
            #[serde(default)]
            traits: Traits,
            keywords: Option<IgnoredAny>,
        }
        #[derive(Default, Deserialize)]
        struct Traits {
            document: Option<bool>,
        }
        #[derive(Deserialize)]
        struct Edit {
            settings: Value,
            style: Option<Value>,
        }
        #[derive(Deserialize)]
        struct Version {
            name: String,
            edit: Value,
            style: Option<Value>,
        }
        let mut page: Page = serde_json::from_slice(json)?;
        let untold = page.assets.iter().filter(|asset| asset.taken_by_contributor.is_none()).map(|asset| asset.id);
        let untold = untold.collect();
        let tells_contents = page.assets.iter().any(|asset| asset.traits.document.is_some());
        let tells_labels = page.assets.iter().any(|asset| asset.keywords.is_some());
        let named = |Version { name, edit, style }: Version| Some((name, Settings::with_style(edit, style)?));
        let kept = |asset: &mut Asset| {
            let states = NamedStates::new(std::mem::take(&mut asset.versions).into_iter().filter_map(named));
            (!states.is_empty()).then_some((asset.id, states))
        };
        let versions = page.assets.iter_mut().filter_map(kept).collect();
        let edit = |Asset { id, edit, .. }: Asset| {
            let Edit { settings, style } = edit?;
            Some((id, Settings::with_style(settings, style)?))
        };
        let edits = page.assets.into_iter().filter_map(edit).collect();
        Ok(Self { rows: without_unreadable(json)?, edits, versions, untold, tells_contents, tells_labels })
    }
}

/// An asset or a page of them. An edit that only a later version can read is left out, lest it holds up all the rest.
pub(super) fn without_unreadable<T: DeserializeOwned>(json: &[u8]) -> serde_json::Result<T> {
    serde_json::from_slice(json).or_else(|_| {
        let mut answer: Value = serde_json::from_slice(json)?;
        match answer.get_mut("assets").and_then(Value::as_array_mut) {
            Some(assets) => assets.iter_mut().for_each(leave_out_unreadable),
            None => leave_out_unreadable(&mut answer),
        }
        serde_json::from_value(answer)
    })
}

fn leave_out_unreadable(asset: &mut Value) {
    let is_edit = |edit: &Value| PhotoEdit::deserialize(edit).is_ok();
    let is_style = |style: &Value| Option::<EditStyle>::deserialize(style).is_ok();
    if let Some(edit) = asset.get_mut("edit").and_then(Value::as_object_mut) {
        // Its state and its picture still count.
        if let Some(settings) = edit.get_mut("settings").filter(|settings| !is_edit(settings)) {
            *settings = json!(PhotoEdit::none());
        }
        if edit.get("style").is_some_and(|style| !is_style(style)) {
            edit.remove("style");
        }
    }
    if let Some(versions) = asset.get_mut("versions").and_then(Value::as_array_mut) {
        versions
            .retain(|version| version.get("edit").is_some_and(is_edit) && version.get("style").is_none_or(is_style));
    }
}

/// Applies every page from where the store stands to the server's latest change. Each page is applied with its cursor
/// in one transaction, so an interrupted sync goes on from the last page applied. A cursor the server can no longer
/// continue from starts a resync. Fails once the stay of the account has ended. `epoch` is what
/// [`Store::begin_refresh`] returned. Says whether albums may be counted wrong, since the sync brought something that the
/// list of albums from before it may not know of: then both are to be asked for once more.
pub(crate) async fn run(client: &Client, store: &Store, stay: &Stay, epoch: i64, rows: u32) -> crate::Result<bool> {
    let mut has_brought = false;
    loop {
        let state = store.sync_state()?;
        match client.sync(state.cursor.as_deref(), rows).await {
            Ok(page) => {
                let has_outrun = stay.keep(|| store.apply_page(&page, epoch)).ok_or(crate::Error::SignedOut)??;
                let SyncPage { assets, album_assets, tombstones, .. } = &page.rows;
                has_brought |= !(assets.is_empty() && album_assets.is_empty() && tombstones.is_empty());
                if !page.rows.has_more {
                    return Ok(has_outrun && has_brought);
                }
            }
            // Without a cursor the server has nothing to refuse, so a second answer like this is an error.
            Err(Error::Api { status: 410, code, .. }) if code == code::RESYNC_REQUIRED && state.cursor.is_some() => {
                stay.keep(|| store.begin_resync()).ok_or(crate::Error::SignedOut)??;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// Has the sync start over when the store has assets from before their server knew collections and it does by now, and
/// says whether it is to run again. A server that does not is asked again after every sync, as it may be brought up to
/// date any time.
pub(crate) async fn begins_anew(client: &Client, store: &Store, stay: &Stay) -> crate::Result<bool> {
    if !store.lacks_traits()? {
        return Ok(false);
    }
    let tells = match client.tells_collections().await {
        Ok(tells) => tells,
        // That it cannot say now is no reason to call the sync that worked a failure.
        Err(Error::Api { .. } | Error::Malformed(_)) => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let note = || {
        store.set_tells_collections(tells)?;
        if tells { store.begin_resync() } else { Ok(()) }
    };
    stay.keep(note).ok_or(crate::Error::SignedOut)??;
    Ok(tells)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_cannot_be_read_is_left_out() {
        let odd = json!({ "contrast": { "low": 5 } });
        let edit = |adjustments: &Value| {
            let mut edit = json!(PhotoEdit::none());
            edit["adjustments"] = adjustments.clone();
            edit
        };
        let fine = json!({ "contrast": 5.0 });
        let version = |name: &str, adjustments: &Value, style: Value| json!({ "name": name, "edit": edit(adjustments), "style": style });
        let mut asset = json!({
            "edit": { "settings": edit(&odd), "state": "ready", "style": { "strength": "half" } },
            "versions": [
                version("Odd", &odd, Value::Null), version("Styled", &fine, json!({ "own": odd })),
                version("Fine", &fine, json!({ "strength": 50.0 })),
            ],
        });
        leave_out_unreadable(&mut asset);
        assert_eq!(asset["edit"], json!({ "settings": PhotoEdit::none(), "state": "ready" }));
        assert_eq!(asset["versions"], json!([version("Fine", &fine, json!({ "strength": 50.0 }))]));

        let mut whole = json!({ "edit": { "settings": edit(&fine), "state": "ready", "style": null } });
        let before = whole.clone();
        leave_out_unreadable(&mut whole);
        assert_eq!(whole, before);
        let mut without = json!({ "edit": null });
        leave_out_unreadable(&mut without);
        assert_eq!(without, json!({ "edit": null }));
        assert!(without_unreadable::<SyncPage>(br#"{ "assets": "none" }"#).is_err());
        assert!(without_unreadable::<SyncPage>(b"{").is_err());
    }
}
