//! Looks, presets and the correction, fitted to a photo here: by the same thumbnail and the same function as on the
//! server, so both find the same settings.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use elea_color::Base;
use elea_editing::{
    Colour, Darkroom, Fitting, FittingProblem, Ground, Image, Offer, Presets, Sitting, without_exposure,
};
use elea_protocol::{EditStyle, PresetCreate};
use serde_json::Value;

use super::Source;
use crate::model::ImageSize;
use crate::{Backend, Error, ErrorKind, Event, Inner, Library, Result, elea, lock};

impl Library {
    /// The correction, the built-in looks in their order and the user's presets as the server last sent them.
    pub fn offers(&self) -> Result<Vec<Offer>> {
        Ok(self.presets()?.offers())
    }

    /// How many presets are not among the offers, because only a later version knows all their settings.
    pub fn later_presets(&self) -> Result<usize> {
        Ok(self.presets()?.later())
    }

    /// Which of the offers a style is: none when it is one of a preset that was changed or deleted since.
    pub fn offer_of(&self, style: &EditStyle) -> Result<Option<String>> {
        Ok(self.presets()?.offer_of(style))
    }

    /// Reads the presets again in the background; [`Event::PresetsChanged`] tells of new ones. An Elea server only.
    pub fn refresh_presets(&self) {
        let Some(session) = self.inner.live_session() else { return };
        let Backend::Elea(client) = session.backend else { return };
        let inner = Arc::clone(&self.inner);
        let asked = self.inner.ask_presets();
        self.inner.runtime.spawn(async move {
            // Offline those of the last time stay.
            if let Ok(presets) = inner.noting(&client, client.presets().await) {
                let _ = session.stay.keep(|| inner.keep_presets(asked, &presets));
            }
        });
    }

    /// Keeps light and colour of a photo as a preset, with its exposure and white balance only if `whole`: they are right for
    /// that one photo. Refused with [`Error::LaterEdit`] where only a later version knows all of them, which would be
    /// missing in the preset. Blocks; call it from a worker thread.
    pub fn create_preset(&self, colour: &Colour, name: &str, group: Option<&str>, whole: bool) -> Result<()> {
        if !colour.is_all_known() {
            return Err(Error::LaterEdit);
        }
        let mut adjustments = if whole { colour.adjustments.clone() } else { without_exposure(&colour.adjustments) };
        // That of a preset is always the one of a picture.
        colour.base.carry(Base::Picture, &mut adjustments, None, &mut []);
        let preset = PresetCreate {
            name: name.trim().to_owned(),
            group: group.map(|group| group.trim().to_owned()),
            adjustments,
        };
        let session = self.live_session()?;
        let Backend::Elea(client) = &session.backend else { return Err(Error::Unsupported) };
        let presets = self.inner.runtime.block_on(async {
            client.create_preset(&preset).await?;
            let asked = self.inner.ask_presets();
            // Made, whatever comes of this.
            Ok::<_, elea::Error>(client.presets().await.ok().map(|presets| (asked, presets)))
        });
        if let Some((asked, presets)) = self.inner.noting(client, presets)? {
            session.stay.keep(|| self.inner.keep_presets(asked, &presets)).transpose()?;
        }
        Ok(())
    }

    /// The photo with `key` as styles are fitted to it, for tiles of `side` pixels. `room` is that of the photo. Blocks;
    /// call it from a worker thread.
    #[must_use]
    pub fn sitting(&self, key: i64, ground: &Ground, room: &Darkroom, side: u32) -> Sitting {
        let thumbnail =
            self.photo_source(key).and_then(|photo| self.file_picture(Source::Anywhere, &photo, ImageSize::Regular));
        Sitting::new(ground, thumbnail.as_ref().map_err(problem_of), room, side)
    }

    /// All of an offer on the photo; `None` when there is no such offer any more. Blocks; call it from a worker thread.
    pub fn fitting(&self, sitting: &Sitting, id: &str) -> Result<Option<Fitting>> {
        let offer = self.offers()?.into_iter().find(|offer| offer.id() == id);
        Ok(offer.map(|offer| sitting.fitting(&offer, |sha256| self.look(sha256, Source::Anywhere))))
    }

    /// As [`Self::fitting`], for a photo that only stands for others, each of which is fitted on its own.
    pub fn example(&self, sitting: &Sitting, id: &str) -> Result<Option<Fitting>> {
        let offer = self.offers()?.into_iter().find(|offer| offer.id() == id);
        Ok(offer.map(|offer| sitting.example(&offer, |sha256| self.look(sha256, Source::Anywhere))))
    }

    /// The middle of what is shown of a photo as a square, with all of `style` or without any. `room` is that of the
    /// photo. Blocks; call it from a worker thread.
    pub fn tile(&self, room: &Darkroom, sitting: &Sitting, style: Option<&EditStyle>) -> Result<Image> {
        Ok(sitting.tile(room, style, |adjustments| self.development(room, Base::Picture, adjustments, &[], false))?)
    }

    fn presets(&self) -> Result<Arc<Presets>> {
        let mut held = lock(&self.inner.presets);
        if let Some(presets) = &*held {
            return Ok(Arc::clone(presets));
        }
        let presets = Arc::new(Presets::read(&self.inner.store.presets()?));
        *held = Some(Arc::clone(&presets));
        Ok(presets)
    }
}

impl Inner {
    /// To be called before the server is asked for the presets, for [`Inner::keep_presets`].
    pub(crate) fn ask_presets(&self) -> u64 {
        self.presets_asked.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// Keeps the presets the server sent for when it is out of reach, unless what was asked for later is already kept.
    pub(crate) fn keep_presets(&self, asked: u64, presets: &[Value]) -> Result<()> {
        let mut kept = lock(&self.presets_kept);
        if asked < *kept {
            return Ok(());
        }
        *kept = asked;
        if self.store.set_presets(presets)? {
            *lock(&self.presets) = None;
            self.events.send(Event::PresetsChanged);
        }
        Ok(())
    }
}

pub(super) fn problem_of(error: &Error) -> FittingProblem {
    match error {
        Error::Elea(error) if error.code() == Some(elea::code::NOT_READY) => FittingProblem::NotReady,
        // Until the user signs in again. The app tells them of that elsewhere.
        Error::SignedOut | Error::NotKept => FittingProblem::Offline,
        _ => match error.kind() {
            ErrorKind::Offline | ErrorKind::OriginalsAway | ErrorKind::Tls | ErrorKind::SignedOut => {
                FittingProblem::Offline
            }
            _ => FittingProblem::Failed,
        },
    }
}

#[cfg(test)]
mod tests {
    use elea_color::built_in_look_keys;
    use elea_editing::Editor;
    use elea_protocol::{Adjustments, Look};
    use serde_json::json;

    use super::*;
    use crate::elea::testing::{MemorySecrets, open, paths};

    fn saved(id: &str, name: &str, adjustments: &Value) -> Value {
        json!({ "id": id, "name": name, "group": null, "adjustments": adjustments, "notes": [], "createdAt": "later" })
    }

    #[test]
    fn presets_outlive_a_restart() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (paths, secrets) = (paths(&directory), MemorySecrets::default());
        let (library, events) = open(&paths, &secrets);
        assert_eq!(library.offers().expect("offers").len(), 1 + built_in_look_keys().len());
        let presets = [saved("b", "B", &json!({ "contrast": 5.0 })), saved("a", "A", &json!({ "halation": 1.0 }))];
        library.inner.keep_presets(library.inner.ask_presets(), &presets).expect("keep");
        assert!(matches!(events.try_recv(), Ok(Event::PresetsChanged)));
        library.inner.keep_presets(library.inner.ask_presets(), &presets).expect("keep");
        assert!(events.try_recv().is_err(), "nothing changed");
        drop(library);

        let (library, _events) = open(&paths, &secrets);
        let ids: Vec<_> = library.offers().expect("offers").iter().map(Offer::id).collect();
        assert_eq!((ids[0].as_str(), ids.last().map(String::as_str)), ("auto", Some("b")));
        assert_eq!(ids[1], format!("look:{}", built_in_look_keys()[0]));
        assert_eq!(library.later_presets().expect("presets"), 1);
        library.inner.store.clear().expect("clear");
        library.inner.forget_colours();
        assert_eq!(library.offers().expect("offers").len(), 1 + built_in_look_keys().len());
    }

    #[test]
    fn a_late_answer_does_not_take_a_preset_made_since_away() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, events) = open(&paths(&directory), &MemorySecrets::default());
        let (before, after) = (library.inner.ask_presets(), library.inner.ask_presets());
        library.inner.keep_presets(after, &[saved("a", "A", &json!({ "contrast": 5.0 }))]).expect("keep");
        assert!(matches!(events.try_recv(), Ok(Event::PresetsChanged)));

        library.inner.keep_presets(before, &[]).expect("keep");

        assert!(events.try_recv().is_err());
        assert_eq!(library.offers().expect("offers").last().map(Offer::id).as_deref(), Some("a"));
        library.inner.keep_presets(library.inner.ask_presets(), &[]).expect("keep");
        assert_eq!(library.offers().expect("offers").len(), 1 + built_in_look_keys().len(), "a later one counts");
    }

    #[test]
    fn what_only_a_later_version_knows_is_not_left_out_of_a_preset_in_silence() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, _events) = open(&paths(&directory), &MemorySecrets::default());
        let refused = |adjustments: Value| {
            let colour = Colour::of_json([adjustments, Value::Null]);
            [true, false]
                .map(|whole| library.create_preset(&colour, "Mine", None, whole).expect_err("no server").kind())
        };
        assert_eq!(refused(json!({ "contrast": 5.0, "haze": 3 })), [ErrorKind::LaterEdit; 2]);
        assert_eq!(refused(json!({ "contrast": 5.0 })), [ErrorKind::Other; 2], "nobody is signed in");
    }

    #[test]
    fn a_look_without_its_table_cannot_be_laid_on_nor_can_what_is_no_offer() {
        let directory = tempfile::tempdir().expect("temp dir");
        let (library, _events) = open(&paths(&directory), &MemorySecrets::default());
        let look = Look { name: "Swap".to_owned(), lut: Some("a".repeat(64)), strength: 100.0 };
        let imported = json!(Adjustments { look: Some(look), ..Adjustments::default() });
        library.inner.keep_presets(library.inner.ask_presets(), &[saved("1", "Swap", &imported)]).expect("keep");
        let ground = Editor::new((400, 300), None, false).ground();
        let room = Darkroom::new(Image { width: 1, height: 1, pixels: vec![0, 0, 0, 255] });
        let sitting = library.sitting(1, &ground, &room, 1);
        let fitting = |id: &str| library.fitting(&sitting, id).expect("offers");
        assert_eq!(fitting("1"), Some(Fitting { style: None, problem: Some(FittingProblem::Offline) }));
        assert_eq!(fitting("2"), None);
    }
}
