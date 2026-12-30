//! Names for states of photos. The server keeps them on the entries of the history, so a change says which name comes
//! or goes, and what the queue holds is laid over the names the server sent.

use elea_editing::Settings;
use elea_protocol::{MAX_VERSION_NAME, MAX_VERSIONS};
use rusqlite::Transaction;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

use super::Request;
use crate::error::{Error, Result};
use crate::store::name_states;

/// Gives or takes a name of a photo, and nothing else of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct VersionChange {
    pub id: String,
    pub naming: Naming,
}

/// The names that a change of an edit gives and takes. Those of the photo it edits, unless nothing is left to edit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Names {
    pub id: String,
    pub namings: Vec<Naming>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "naming", rename_all = "snake_case")]
pub(crate) enum Naming {
    Keep {
        name: String,
        edit: Settings,
        /// Whether it stands back for a name the state has, for another state with this one and for the most there are.
        #[serde(default)]
        gives_way: bool,
    },
    Rename {
        from: String,
        to: String,
    },
    Drop {
        name: String,
        /// The only state to take it from; without one, whichever has it.
        #[serde(default)]
        of: Option<Settings>,
    },
}

/// What a saved edit is to be kept as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionNames {
    pub name: String,
    /// For what the photo showed before, unless that has a name or is the original.
    pub earlier: Option<String>,
}

/// A state of a photo with the name it is kept under.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct NamedState {
    /// `None` once a queued change took it away, so that the state keeps its place for the next.
    pub name: Option<String>,
    pub edit: Settings,
}

/// The states of a photo that are or just were kept, in the order of the server.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct NamedStates(Vec<NamedState>);

/// A name for a version as the server keeps it.
pub(crate) fn version_name(name: &str) -> Result<String> {
    let name = name.trim();
    if (1..=MAX_VERSION_NAME).contains(&name.chars().count()) && !name.chars().any(char::is_control) {
        Ok(name.to_owned())
    } else {
        Err(Error::InvalidVersionName)
    }
}

impl NamedStates {
    pub fn new(states: impl IntoIterator<Item = (String, Settings)>) -> Self {
        Self(states.into_iter().map(|(name, edit)| NamedState { name: Some(name), edit }).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those with a name.
    pub fn versions(&self) -> impl Iterator<Item = (&str, &Settings)> {
        self.0.iter().filter_map(|state| Some((state.name.as_deref()?, &state.edit)))
    }

    fn name_of(&self, edit: &Settings) -> Option<&str> {
        self.versions().find(|(_, of)| Settings::is_same_state(Some(of), Some(edit))).map(|(name, _)| name)
    }

    fn has(&self, name: &str) -> bool {
        self.versions().any(|(other, _)| other == name)
    }

    fn is_full(&self) -> bool {
        self.versions().count() >= MAX_VERSIONS
    }

    fn named(&mut self, name: &str) -> Option<&mut NamedState> {
        self.0.iter_mut().find(|state| state.name.as_deref() == Some(name))
    }

    /// What keeps a state under a name; `None` when it has that already.
    pub fn keeping(&self, name: &str, edit: Option<Settings>) -> Result<Option<Naming>> {
        let name = version_name(name)?;
        let edit = edit.ok_or(Error::UnknownVersion)?;
        let own = self.name_of(&edit);
        if own == Some(&name) {
            return Ok(None);
        }
        if own.is_none() && !self.has(&name) && self.is_full() {
            return Err(Error::TooManyVersions);
        }
        Ok(Some(Naming::Keep { name, edit, gives_way: false }))
    }

    pub fn renaming(&self, from: &str, to: &str) -> Result<Option<Naming>> {
        let to = version_name(to)?;
        if !self.has(from) {
            return Err(Error::UnknownVersion);
        }
        if from == to {
            return Ok(None);
        }
        if self.has(&to) {
            return Err(Error::VersionExists);
        }
        Ok(Some(Naming::Rename { from: from.to_owned(), to }))
    }

    /// What keeps a photo that is saved as `after` under `names`.
    pub fn saving(
        &self,
        names: &VersionNames,
        before: Option<&Settings>,
        after: Option<&Settings>,
    ) -> Result<Vec<Naming>> {
        let Some(after) = after else { return Ok(Vec::new()) };
        let mut namings =
            vec![Naming::Keep { name: version_name(&names.name)?, edit: after.clone(), gives_way: false }];
        let is_unnamed =
            |before: &&Settings| !Settings::is_same_state(Some(before), Some(after)) && self.name_of(before).is_none();
        if let (Some(before), Some(earlier)) = (before.filter(is_unnamed), &names.earlier) {
            namings.push(Naming::Keep { name: version_name(earlier)?, edit: before.clone(), gives_way: true });
        }
        Ok(namings)
    }

    /// What takes these back, where nobody changed the names since.
    pub fn undoing(&self, namings: &[Naming]) -> Vec<Naming> {
        let after = self.with(namings);
        let changed = |states: &Self, others: &Self| -> Vec<(String, Settings)> {
            let is_there = |(name, edit): &(&str, &Settings)| {
                others.versions().any(|(other, of)| other == *name && Settings::is_same_state(Some(of), Some(edit)))
            };
            let left = states.versions().filter(|version| !is_there(version));
            left.map(|(name, edit)| (name.to_owned(), edit.clone())).collect()
        };
        // All names go first, as one of them may be what another state had.
        let given = changed(&after, self).into_iter().map(|(name, edit)| Naming::Drop { name, of: Some(edit) });
        let taken = changed(self, &after).into_iter();
        given.chain(taken.map(|(name, edit)| Naming::Keep { name, edit, gives_way: true })).collect()
    }

    pub fn with(&self, namings: &[Naming]) -> Self {
        let mut states = self.clone();
        for naming in namings {
            states.apply(naming);
        }
        states
    }

    fn apply(&mut self, naming: &Naming) {
        match naming {
            Naming::Keep { name, edit, gives_way } => self.keep(name, edit, *gives_way),
            Naming::Rename { from, to } => {
                if !self.has(to)
                    && let Some(state) = self.named(from)
                {
                    state.name = Some(to.clone());
                }
            }
            Naming::Drop { name, of } => {
                let is_meant = |state: &&mut NamedState| {
                    of.as_ref().is_none_or(|of| Settings::is_same_state(Some(of), Some(&state.edit)))
                };
                if let Some(state) = self.named(name).filter(is_meant) {
                    state.name = None;
                }
            }
        }
    }

    fn keep(&mut self, name: &str, edit: &Settings, gives_way: bool) {
        let is_same = |state: &NamedState| Settings::is_same_state(Some(&state.edit), Some(edit));
        let place = |is_named: bool| self.0.iter().position(|state| state.name.is_some() == is_named && is_same(state));
        let (kept, known) = (place(true), place(false));
        if gives_way && (kept.is_some() || self.has(name) || self.is_full()) {
            return;
        }
        if let Some(holder) = self.named(name) {
            holder.name = None;
        }
        let name = Some(name.to_owned());
        match kept.or(known) {
            Some(place) => self.0[place].name = name,
            None => self.0.push(NamedState { name, edit: edit.clone() }),
        }
    }
}

impl Names {
    /// As `setPhotoEdit` takes them.
    pub(super) fn to_keep(&self) -> Option<serde_json::Value> {
        let mut kept = self.namings.iter().filter_map(|naming| match naming {
            Naming::Keep { name, .. } => Some(name),
            _ => None,
        });
        let name = kept.next()?;
        Some(kept.next().map_or_else(|| json!({ "name": name }), |earlier| json!({ "name": name, "earlier": earlier })))
    }

    pub(super) fn apply(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        name_states(transaction, &self.id, &self.namings)
    }
}

impl VersionChange {
    /// As JSON, since the types of the protocol would leave out what a later version wrote. `None` for a photo that is
    /// on no Elea server.
    pub(super) fn request(&self, id: Uuid) -> Option<Request> {
        let asset_id = Uuid::parse_str(&self.id).ok()?;
        let command = match &self.naming {
            Naming::Keep { name, edit, .. } => {
                let (edit, style) = Settings::to_send(Some(edit));
                json!({ "type": "keepPhotoVersion", "assetId": asset_id, "name": name, "edit": edit, "style": style })
            }
            Naming::Rename { from, to } => {
                json!({ "type": "renamePhotoVersion", "assetId": asset_id, "from": from, "to": to })
            }
            Naming::Drop { name, .. } => json!({ "type": "dropPhotoVersion", "assetId": asset_id, "name": name }),
        };
        Some(Request::Edit(json!({ "id": id, "command": command })))
    }

    pub(super) fn apply(&self, transaction: &Transaction<'_>) -> rusqlite::Result<()> {
        name_states(transaction, &self.id, std::slice::from_ref(&self.naming))
    }
}
