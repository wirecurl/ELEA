//! The states of photos that are kept under names.

use elea_editing::Settings;
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::edits::{Editable, editable};
use super::{Store, insert_change, lock};
use crate::changes::{Change, Json, NamedStates, Naming, VersionChange, read_edit};
use crate::error::{Error, Result};

/// A state of a photo that is kept under a name.
#[derive(Debug, Clone, PartialEq)]
pub struct PhotoVersion {
    pub name: String,
    pub edit: Settings,
    /// Whether it is what the photo shows.
    pub is_shown: bool,
}

/// Reads a column that holds [`NamedStates`]; null for none.
pub(crate) fn read_states(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<NamedStates> {
    Ok(row.get::<_, Option<Json<_>>>(column)?.map(|Json(states)| states).unwrap_or_default())
}

pub(super) fn states_of(connection: &Connection, id: &str) -> rusqlite::Result<NamedStates> {
    let states = connection
        .prepare_cached("SELECT versions FROM assets WHERE id = ?1")?
        .query_row([id], |row| read_states(row, 0))
        .optional()?;
    Ok(states.unwrap_or_default())
}

impl Store {
    /// The versions of a photo in the order of the server; none for a video and what the store does not know.
    pub fn versions(&self, key: i64) -> Result<Vec<PhotoVersion>> {
        let connection = lock(&self.reader);
        let found = connection
            .prepare_cached("SELECT versions, edit FROM assets WHERE key = ?1 AND is_video = 0")?
            .query_row([key], |row| Ok((read_states(row, 0)?, read_edit(row, 1)?)))
            .optional()?;
        let Some((states, shown)) = found else { return Ok(Vec::new()) };
        let version = |(name, edit): (&str, &Settings)| PhotoVersion {
            name: name.to_owned(),
            edit: edit.clone(),
            is_shown: Settings::is_same_state(Some(edit), shown.as_ref()),
        };
        Ok(states.versions().map(version).collect())
    }

    /// Queues what `ask` makes of the versions of a photo. Returns that, unless there is nothing to change.
    pub fn enqueue_naming(
        &self,
        key: i64,
        ask: impl FnOnce(&NamedStates) -> Result<Option<Naming>>,
    ) -> Result<Option<VersionChange>> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let Editable { is_video, photo, .. } = editable(&transaction, key)?.ok_or(Error::Trashed)?;
        if is_video {
            return Err(Error::NotAPhoto);
        }
        let Some(naming) = ask(&states_of(&transaction, &photo.id)?)? else { return Ok(None) };
        let change = VersionChange { id: photo.id, naming };
        insert_change(&transaction, &Change::Version(change.clone()), None)?;
        transaction.commit()?;
        Ok(Some(change))
    }

    /// Notes that the server has a queued edit but not the names that came with it. Says whether the user is to hear of
    /// that, which they are not once they took the edit back.
    pub fn complete_unnamed(&self, id: i64, seq: Option<i64>) -> Result<bool> {
        let mut connection = lock(&self.writer);
        let transaction = connection.transaction()?;
        let change = transaction
            .query_row("SELECT change FROM changes WHERE id = ?1", [id], |row| row.get::<_, Change>(0))
            .optional()?;
        let Some(change) = change else { return Ok(false) };
        super::show_as_on_the_server(&transaction, "id = ?1", id)?;
        transaction.execute("UPDATE changes SET change = ?2 WHERE id = ?1", params![id, change.unnamed()])?;
        super::replay(&transaction)?;
        let is_undone: bool = transaction.query_row(
            "SELECT EXISTS (SELECT 1 FROM changes u JOIN changes c ON c.id = ?1
                WHERE u.id > c.id AND u.change ->> '$.request.edit' = 'undo'
                    AND u.change ->> '$.request.command' = c.command_id)",
            [id],
            |row| row.get(0),
        )?;
        self.note_completed(&transaction, id, seq)?;
        transaction.commit()?;
        Ok(!is_undone)
    }
}

/// Gives and takes names of a photo, on top of those it has here.
pub(crate) fn name_states(transaction: &Transaction<'_>, id: &str, namings: &[Naming]) -> rusqlite::Result<()> {
    let before = states_of(transaction, id)?;
    let states = before.with(namings);
    if states == before {
        return Ok(());
    }
    transaction
        .prepare_cached("UPDATE assets SET versions = ?2 WHERE id = ?1")?
        .execute(params![id, states_column(&states)])
        .map(drop)
}

/// What a column holds for some states, which is null for none.
pub(crate) fn states_column(states: &NamedStates) -> Option<Json<&NamedStates>> {
    (!states.is_empty()).then_some(Json(states))
}

/// Shows the versions of photos as the server has them; the queued changes must be applied again after it.
pub(super) fn show_as_on_the_server(transaction: &Transaction<'_>) -> rusqlite::Result<()> {
    transaction
        .prepare_cached("UPDATE assets SET versions = server_versions WHERE versions IS NOT server_versions")?
        .execute([])
        .map(drop)
}

#[cfg(test)]
mod tests {
    use elea_protocol::{Command, CommandRequest, EDITING, MAX_VERSIONS, VERSIONS_SINCE};
    use serde_json::{Value, json};
    use uuid::Uuid;

    use super::*;
    use crate::changes::{EditRequest, EditUndo, Request, VersionNames};
    use crate::store::mirror::tests::Household;

    struct Album {
        home: Household,
        asset: Value,
        key: i64,
    }

    fn turned(quarters: u8) -> Option<Settings> {
        Settings::turned_by(None, quarters)
    }

    /// As the server has a photo that is turned so far.
    fn version(name: &str, quarters: u8) -> Value {
        json!({ "name": name, "edit": Settings::to_send(turned(quarters).as_ref()).0, "style": null })
    }

    fn names(name: &str, earlier: Option<&str>) -> VersionNames {
        VersionNames { name: name.to_owned(), earlier: earlier.map(str::to_owned) }
    }

    impl Album {
        /// A photo that is turned once and has these versions.
        fn new(versions: &[Value]) -> Self {
            let home = Household::new();
            let asset = home.asset(Uuid::now_v7(), false, home.anna);
            home.sync(&json!({ "assets": [asset] }));
            let key = home.key(Uuid::parse_str(asset["id"].as_str().expect("an id")).expect("an id"));
            let album = Self { home, asset, key };
            album.sync(1, versions);
            album
        }

        fn sync(&self, quarters: u8, versions: &[Value]) {
            let mut asset = self.asset.clone();
            asset["edit"] = json!({ "settings": turned(quarters), "state": "pending", "rendering": null });
            asset["versions"] = json!(versions);
            self.home.sync(&json!({ "assets": [asset] }));
        }

        fn keep(&self, name: &str, state: Option<Settings>) -> Result<bool> {
            let shown = self.home.store.photo_source(self.key)?.and_then(|photo| photo.edits.shown);
            let ask = |states: &NamedStates| states.keeping(name, state.or(shown));
            Ok(self.home.store.enqueue_naming(self.key, ask)?.is_some())
        }

        fn rename(&self, from: &str, to: &str) -> Result<bool> {
            Ok(self.home.store.enqueue_naming(self.key, |states| states.renaming(from, to))?.is_some())
        }

        fn drop(&self, name: &str) {
            let naming = Naming::Drop { name: name.to_owned(), of: None };
            self.home.store.enqueue_naming(self.key, |_| Ok(Some(naming))).expect("drop");
        }

        fn save(&self, quarters: u8, names: &VersionNames) -> Option<EditUndo> {
            let request = EditRequest::Edit {
                steps: Vec::new(),
                knows_perspective: true,
                knows_masks: true,
                knows_spots: true,
                knows_eyes: true,
                knows_light: true,
            };
            self.home.store.enqueue_kept(self.key, names, |_| (turned(quarters), request)).expect("save")
        }

        /// Each with how far it is turned.
        fn versions(&self) -> Vec<(String, u8)> {
            let quarters = |edit: &Settings| Settings::geometry_of(Some(edit)).quarter_turns;
            let versions = self.home.store.versions(self.key).expect("versions");
            versions.iter().map(|version| (version.name.clone(), quarters(&version.edit))).collect()
        }

        fn shown(&self) -> Option<String> {
            let mut versions = self.home.store.versions(self.key).expect("versions").into_iter();
            versions.find(|version| version.is_shown).map(|version| version.name)
        }

        fn queued(&self) -> u32 {
            self.home.store.pending_changes().expect("queue")
        }

        /// What the next change asks a server at this level for, which then has it.
        fn sent_to(&self, editing: u32) -> Value {
            let (id, change) = self.home.store.next_change().expect("next").expect("queued");
            let request = change.request(Uuid::now_v7(), editing).expect("a request");
            self.home.store.complete(id, None).expect("complete");
            match request {
                Request::Edit(sent) => sent["command"].clone(),
                Request::Command(sent) => json!(sent.command),
                Request::Move(_) => panic!("no move"),
            }
        }

        fn sent(&self) -> Value {
            let sent = self.sent_to(EDITING);
            let read = serde_json::from_value::<CommandRequest>(json!({ "id": Uuid::now_v7(), "command": sent }));
            read.expect("the server takes it");
            sent
        }
    }

    fn list<const N: usize>(versions: [(&str, u8); N]) -> Vec<(String, u8)> {
        versions.map(|(name, quarters)| (name.to_owned(), quarters)).to_vec()
    }

    #[test]
    fn versions_come_with_the_photo_in_the_order_of_the_server_and_go_with_it() {
        let album = Album::new(&[version("Nana", 2), version("Chrome", 1)]);
        assert_eq!(album.versions(), list([("Nana", 2), ("Chrome", 1)]));
        assert_eq!(album.shown().as_deref(), Some("Chrome"));
        album.sync(3, &[version("Nana", 2)]);
        assert_eq!((album.versions(), album.shown()), (list([("Nana", 2)]), None));
        album.home.sync(&json!({ "assets": [album.asset] }));
        assert_eq!(album.versions(), []);
        assert_eq!(album.home.store.versions(-1).expect("versions"), []);
    }

    #[test]
    fn what_is_done_to_versions_shows_at_once_and_goes_to_the_server_in_order() {
        let album = Album::new(&[version("Nana", 2)]);
        assert!(album.keep(" Chrome ", None).expect("keep"));
        assert!(album.rename("Nana", "Oma").expect("rename"));
        album.drop("Chrome");
        assert_eq!(album.versions(), list([("Oma", 2)]));
        // Its state keeps its place, so taking that back changes nothing else.
        assert!(album.keep("Chrome", turned(1)).expect("again"));
        assert_eq!(album.versions(), list([("Oma", 2), ("Chrome", 1)]));

        let sent = [(); 4].map(|()| album.sent());
        assert_eq!(
            sent.each_ref().map(|sent| sent["type"].as_str().expect("a type")),
            ["keepPhotoVersion", "renamePhotoVersion", "dropPhotoVersion", "keepPhotoVersion"]
        );
        assert_eq!((&sent[0]["name"], &sent[0]["edit"]["quarterTurns"]), (&json!("Chrome"), &json!(1)));
        assert_eq!((&sent[1]["from"], &sent[1]["to"]), (&json!("Nana"), &json!("Oma")));
        assert_eq!((&sent[2]["name"], &sent[2]["assetId"]), (&json!("Chrome"), &album.asset["id"]));
        album.sync(1, &[version("Chrome", 1), version("Oma", 2)]);
        assert_eq!(album.versions(), list([("Chrome", 1), ("Oma", 2)]), "the queue is let go of");
    }

    #[test]
    fn a_state_nobody_reads_here_is_kept_and_renamed_as_it_came() {
        let mut edit = json!(turned(1));
        edit["adjustments"] = json!({ "contrast": { "low": 5 } });
        let later = json!({ "name": "Later", "edit": edit, "style": null });
        let album = Album::new(&[later]);
        let kept = || album.home.store.versions(album.key).expect("versions").remove(0);
        assert_eq!((json!(kept().edit), kept().is_shown), (edit.clone(), false));
        assert!(album.rename("Later", "Mine").expect("rename"));
        assert_eq!((kept().name.as_str(), json!(kept().edit)), ("Mine", edit.clone()));

        let mut asset = album.asset.clone();
        asset["edit"] = json!({ "settings": edit, "state": "pending", "rendering": null });
        album.home.sync(&json!({ "assets": [asset] }));
        album.sent_to(EDITING);
        assert!(album.keep("Now", None).expect("keep"));
        assert_eq!(album.sent_to(EDITING)["edit"], edit);
    }

    #[test]
    fn a_state_has_one_name_and_a_name_one_state() {
        let album = Album::new(&[version("Nana", 2), version("Chrome", 1)]);
        assert!(!album.keep("Chrome", None).expect("it has it already"));
        assert!(album.keep("Nana", None).expect("keep"));
        assert_eq!(album.versions(), list([("Nana", 1)]), "the other state lost it, this one its own");
        assert_eq!(album.queued(), 1);
    }

    #[test]
    fn what_the_server_would_refuse_is_not_queued() {
        let full: Vec<Value> = (0..MAX_VERSIONS)
            .map(|index| json!({ "name": index.to_string(), "edit": exposed(index), "style": null }))
            .collect();
        let album = Album::new(&full);
        assert!(matches!(album.keep("New", None), Err(Error::TooManyVersions)));
        assert!(matches!(album.rename("Nobody", "New"), Err(Error::UnknownVersion)));
        assert!(matches!(album.rename("0", "1"), Err(Error::VersionExists)));
        assert!(!album.rename("0", " 0 ").expect("the same"));
        for name in ["", "  ", "a\tb", "a\nb", &"n".repeat(81)] {
            assert!(matches!(album.keep(name, None), Err(Error::InvalidVersionName)), "{name:?}");
            assert!(matches!(album.rename("0", name), Err(Error::InvalidVersionName)), "{name:?}");
        }
        assert_eq!(album.queued(), 0);
        // One that takes the name of another does not make it one more.
        assert!(album.keep("0", None).expect("keep"));
        assert!(album.rename("1", &"ä".repeat(80)).expect("as many characters as there may be"));

        let plain = Album::new(&[]);
        plain.home.sync(&json!({ "assets": [plain.asset] }));
        assert!(matches!(plain.keep("Original", None), Err(Error::UnknownVersion)), "it is always there");
    }

    /// Light that tells a state from the others.
    fn exposed(index: usize) -> Value {
        json!({
            "mirrored": false, "quarterTurns": 0, "straighten": 0.0, "adjustments": { "contrast": index + 1 },
            "crop": { "left": 0.0, "top": 0.0, "width": 1.0, "height": 1.0 },
        })
    }

    #[test]
    fn a_video_and_a_photo_in_the_trash_have_no_versions_to_change() {
        let album = Album::new(&[version("Nana", 2)]);
        let id = album.home.id(album.key).to_string();
        album.home.store.enqueue(&[Change::Trash { ids: vec![id] }]).expect("trash");
        assert!(matches!(album.keep("New", None), Err(Error::Trashed)));
        let mut video = album.home.asset(Uuid::now_v7(), false, album.home.anna);
        video["kind"] = json!("video");
        album.home.sync(&json!({ "assets": [video] }));
        let video = album.home.key(Uuid::parse_str(video["id"].as_str().expect("an id")).expect("an id"));
        let asked = album.home.store.enqueue_naming(video, |_| panic!("nothing to ask"));
        assert!(matches!(asked, Err(Error::NotAPhoto)));
        assert_eq!(album.home.store.versions(video).expect("versions"), []);
    }

    #[test]
    fn an_edit_is_saved_under_a_name_and_what_the_photo_showed_before_under_another() {
        let album = Album::new(&[]);
        album.save(3, &names("Chrome", Some("Version 1"))).expect("something changed");
        assert_eq!(album.versions(), list([("Chrome", 3), ("Version 1", 1)]));
        assert_eq!(album.shown().as_deref(), Some("Chrome"));
        let sent = album.sent();
        assert_eq!(sent["keep"], json!({ "name": "Chrome", "earlier": "Version 1" }));
        assert_eq!(sent["edit"]["quarterTurns"], 3);

        // It has a name now.
        album.save(2, &names("Nana", Some("Version 2"))).expect("something changed");
        assert_eq!(album.sent()["keep"], json!({ "name": "Nana" }));
        assert_eq!(album.versions(), list([("Chrome", 3), ("Version 1", 1), ("Nana", 2)]));
    }

    #[test]
    fn the_original_is_not_kept_before_or_after_an_edit() {
        let album = Album::new(&[]);
        album.save(0, &names("Original", Some("Version 1"))).expect("something changed");
        assert_eq!((album.versions(), album.sent().get("keep")), (vec![], None));
        album.save(1, &names("Chrome", Some("Version 1"))).expect("something changed");
        assert_eq!(album.versions(), list([("Chrome", 1)]));
        assert_eq!(album.sent()["keep"], json!({ "name": "Chrome" }));
    }

    #[test]
    fn a_saved_edit_that_changes_only_the_name_can_be_undone() {
        let album = Album::new(&[]);
        let undo = album.save(1, &names("Chrome", None)).expect("the name is new");
        assert_eq!(album.versions(), list([("Chrome", 1)]));
        album.home.store.undo_edits(vec![undo]).expect("undo");
        assert_eq!(album.versions(), []);
    }

    #[test]
    fn undoing_a_save_takes_its_names_back_and_returns_those_it_took() {
        let album = Album::new(&[version("Nana", 2)]);
        let undo = album.save(3, &names("Nana", Some("Version 1"))).expect("something changed");
        assert_eq!(album.versions(), list([("Nana", 3), ("Version 1", 1)]));
        album.home.store.undo_edits(vec![undo]).expect("undo");
        assert_eq!(album.versions(), list([("Nana", 2)]));
        album.sent();
        let undone = album.sent();
        assert_eq!(
            (undone["type"].as_str(), undone.get("keep")),
            (Some("undoPhotoEdit"), None),
            "it knows them itself"
        );
    }

    #[test]
    fn undoing_a_save_leaves_names_that_were_changed_since_and_goes_on_after_a_later_edit() {
        let album = Album::new(&[]);
        let undo = album.save(3, &names("Chrome", Some("Version 1"))).expect("something changed");
        assert!(album.rename("Version 1", "Mine").expect("rename"));
        album.save(2, &names("Nana", None)).expect("something changed");
        album.home.store.undo_edits(vec![undo]).expect("undo");
        assert_eq!(album.versions(), list([("Mine", 1), ("Nana", 2)]));
        assert_eq!(album.shown().as_deref(), Some("Nana"), "edited since");
    }

    #[test]
    fn a_name_the_server_refuses_is_gone_and_what_else_was_saved_stays() {
        let album = Album::new(&[]);
        let store = &album.home.store;
        album.save(3, &names("Chrome", None)).expect("something changed");
        assert!(album.keep("Mine", turned(1)).expect("keep"));
        let (id, change) = store.next_change().expect("next").expect("queued");
        assert!(change.is_named());
        assert!(store.complete_unnamed(id, Some(7)).expect("complete"), "the user is to hear of it");
        assert_eq!((album.versions(), album.queued()), (list([("Mine", 1)]), 1));
        let shown = store.photo_source(album.key).expect("source").expect("the photo").edits.shown;
        assert_eq!(shown, turned(3));

        let undone = Album::new(&[]);
        let undo = undone.save(3, &names("Chrome", None)).expect("something changed");
        undone.home.store.undo_edits(vec![undo]).expect("undo");
        let (id, _) = undone.home.store.next_change().expect("next").expect("queued");
        assert!(!undone.home.store.complete_unnamed(id, None).expect("complete"), "they took it back");
        assert_eq!(undone.versions(), []);
    }

    #[test]
    fn an_edit_the_server_refuses_takes_its_names_along() {
        let album = Album::new(&[version("Nana", 2)]);
        album.save(3, &names("Nana", Some("Version 1"))).expect("something changed");
        album.home.refuse();
        assert_eq!((album.versions(), album.shown()), (list([("Nana", 2)]), None));
    }

    #[test]
    fn a_queued_name_stays_on_top_of_what_the_server_sends_and_goes_when_it_is_refused() {
        let album = Album::new(&[version("Nana", 2)]);
        assert!(album.keep("Chrome", None).expect("keep"));
        album.sync(1, &[version("Oma", 2)]);
        assert_eq!(album.versions(), list([("Oma", 2), ("Chrome", 1)]));
        album.home.refuse();
        assert_eq!(album.versions(), list([("Oma", 2)]));
    }

    #[test]
    fn a_refused_deletion_brings_the_versions_back() {
        let album = Album::new(&[version("Nana", 2)]);
        assert!(album.keep("Chrome", None).expect("keep"));
        album.home.send();
        let id = album.home.id(album.key).to_string();
        album.home.store.enqueue(&[Change::Delete { ids: vec![id] }]).expect("delete");
        assert_eq!(album.versions(), []);
        album.home.refuse();
        assert_eq!(album.versions(), list([("Nana", 2), ("Chrome", 1)]));
    }

    /// Such a state is told apart by all that is in it, and goes to the server as it came.
    #[test]
    fn states_of_a_later_version_are_kept_as_they_are() {
        let later = |haze: i32| {
            let mut edit = exposed(1);
            edit["adjustments"]["haze"] = json!(haze);
            edit["hologram"] = json!({ "depth": haze });
            edit
        };
        let named = |name: &str, haze| json!({ "name": name, "edit": later(haze), "style": null });
        let album = Album::new(&[named("One", 1), named("Two", 2)]);
        let mut asset = album.asset.clone();
        asset["edit"] = json!({ "settings": later(2), "state": "pending", "rendering": null });
        asset["versions"] = json!([named("One", 1), named("Two", 2)]);
        album.home.sync(&json!({ "assets": [asset] }));
        assert_eq!(album.shown().as_deref(), Some("Two"));
        assert!(album.keep("Three", None).expect("keep"));
        let versions = album.home.store.versions(album.key).expect("versions");
        assert_eq!(versions.iter().map(|version| &version.name).collect::<Vec<_>>(), ["One", "Three"]);
        assert_eq!(album.sent_to(EDITING)["edit"], later(2));
    }

    #[test]
    fn a_server_before_versions_hears_of_none() {
        let album = Album::new(&[]);
        album.save(3, &names("Chrome", None)).expect("something changed");
        assert!(album.keep("Mine", turned(1)).expect("keep"));
        let sent = album.sent_to(VERSIONS_SINCE - 1);
        assert!(sent.get("keep").is_none(), "{sent}");
        let (_, change) = album.home.store.next_change().expect("next").expect("queued");
        assert!(change.is_beyond(VERSIONS_SINCE - 1) && !change.is_beyond(VERSIONS_SINCE));
    }

    #[test]
    fn a_style_goes_with_the_state_that_is_kept() {
        let album = Album::new(&[]);
        let style = json!({ "strength": 100.0, "name": "Mine", "fitted": { "tint": 4.0 } });
        let mut edit = exposed(1);
        edit["adjustments"] = json!({ "tint": 4.0 });
        assert!(album.keep("Mine", Settings::with_style(edit, Some(style.clone()))).expect("keep"));
        let command = serde_json::from_value(json!({ "id": Uuid::now_v7(), "command": album.sent() }));
        let CommandRequest { command: Command::KeepPhotoVersion(kept), .. } = command.expect("the server takes it")
        else {
            panic!("a version")
        };
        assert_eq!((kept.edit.adjustments.tint, json!(kept.style)), (4.0, style));
    }
}
