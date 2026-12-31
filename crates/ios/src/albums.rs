use elea_library::{AlbumChanged, AlbumSummary, Scope};

use crate::{Engine, Photo, Problem};

/// What the user is in an album.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AlbumRole {
    /// Names and deletes it, and takes any photo out.
    Owner,
    /// Adds photos and takes out those they added.
    Contributor,
    Viewer,
}

impl From<elea_library::AlbumRole> for AlbumRole {
    fn from(role: elea_library::AlbumRole) -> Self {
        match role {
            elea_library::AlbumRole::Owner => Self::Owner,
            elea_library::AlbumRole::Contributor => Self::Contributor,
            elea_library::AlbumRole::Viewer => Self::Viewer,
        }
    }
}

/// The order an album is shown in on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum AlbumOrder {
    /// By when they were taken, the earliest first.
    Oldest,
    Newest,
    /// What was added to the album last comes first.
    Added,
}

impl From<elea_library::AlbumOrder> for AlbumOrder {
    fn from(order: elea_library::AlbumOrder) -> Self {
        match order {
            elea_library::AlbumOrder::Oldest => Self::Oldest,
            elea_library::AlbumOrder::Newest => Self::Newest,
            elea_library::AlbumOrder::Added => Self::Added,
        }
    }
}

impl From<AlbumOrder> for elea_library::AlbumOrder {
    fn from(order: AlbumOrder) -> Self {
        match order {
            AlbumOrder::Oldest => Self::Oldest,
            AlbumOrder::Newest => Self::Newest,
            AlbumOrder::Added => Self::Added,
        }
    }
}

/// An album of the user's or one shared with them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
#[expect(clippy::struct_excessive_bools, reason = "independent facts of the album")]
pub struct Album {
    pub id: String,
    pub name: String,
    pub count: u32,
    /// The photo it is shown by; nothing where none can be shown.
    pub cover: Option<i64>,
    /// Somebody chose the cover, not the server.
    pub is_cover_chosen: bool,
    pub role: AlbumRole,
    /// The name of whose it is; nothing if that is the user.
    pub owner: Option<String>,
    /// With how many people it is shared.
    pub members: u32,
    /// It fills itself by criteria, so nobody adds anything to it or takes it out.
    pub is_smart: bool,
    /// Something its criteria name is gone, so photos may be missing.
    pub lacks_criteria: bool,
    /// What is in it is known here; else that is still to be read from the server.
    pub is_read: bool,
}

impl From<AlbumSummary> for Album {
    fn from(album: AlbumSummary) -> Self {
        Self {
            id: album.id,
            name: album.name,
            count: album.count,
            cover: album.cover,
            is_cover_chosen: album.is_cover_chosen,
            role: album.role.into(),
            owner: album.owner,
            members: album.members,
            is_smart: album.is_smart,
            lacks_criteria: album.lacks_criteria,
            is_read: album.is_read,
        }
    }
}

/// What adding to an album or taking out of it did.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AlbumChange {
    /// How many photos came or went; those that were as wanted before do not count.
    pub count: u32,
    /// Takes it back when handed to [`Engine::undo_in_album`]; empty when there is nothing to undo.
    pub undo: String,
}

impl From<AlbumChanged> for AlbumChange {
    fn from(changed: AlbumChanged) -> Self {
        Self { count: u32::try_from(changed.count).unwrap_or(u32::MAX), undo: changed.undo }
    }
}

/// Changes show at once and reach the server when they can, unless it is said that they need it.
#[uniffi::export]
impl Engine {
    /// The user's albums and those shared with them, the one with the newest photo first.
    pub fn albums(&self) -> Result<Vec<Album>, Problem> {
        let albums = self.ask(elea_library::Library::albums)?;
        Ok(albums.into_iter().map(Album::from).collect())
    }

    /// What is in an album, in its order.
    pub fn album_photos(&self, album: String) -> Result<Vec<Photo>, Problem> {
        let rows = self.ask(|library| library.timeline(&Scope::Album(album)))?;
        Ok(rows.into_iter().map(Photo::from).collect())
    }

    /// Reads what is in an album from the server and keeps it up to date until [`Engine::close_album`].
    /// [`crate::Event::AlbumRead`] tells how the first of that went.
    pub fn open_album(&self, album: String) {
        self.library.open_album(&album);
    }

    /// Ends what one [`Engine::open_album`] began.
    pub fn close_album(&self, album: String) {
        self.library.close_album(&album);
    }

    pub fn album_order(&self, album: String) -> Result<AlbumOrder, Problem> {
        self.ask(|library| library.album_order(&album)).map(AlbumOrder::from)
    }

    /// Has this device show the album in another order, which is no change to the album.
    pub fn set_album_order(&self, album: String, order: AlbumOrder) -> Result<(), Problem> {
        self.ask(|library| library.set_album_order(&album, order.into()))
    }

    /// Makes an album of the user's and returns its id.
    pub fn create_album(&self, name: String) -> Result<String, Problem> {
        self.ask(|library| library.create_album(&name))
    }

    pub fn rename_album(&self, album: String, name: String) -> Result<(), Problem> {
        self.ask(|library| library.rename_album(&album, &name))
    }

    /// Deletes an album of the user's for everyone who sees it. What is in it stays in the library.
    pub fn delete_album(&self, album: String) -> Result<(), Problem> {
        self.ask(|library| library.delete_album(&album))
    }

    /// Leaves an album of somebody else, along with what the user added to it. Needs the server.
    pub fn leave_album(&self, album: String) -> Result<(), Problem> {
        self.ask(|library| library.leave_album(&album))
    }

    pub fn add_to_album(&self, album: String, keys: Vec<i64>) -> Result<AlbumChange, Problem> {
        self.ask(|library| library.add_to_album(&album, &keys)).map(AlbumChange::from)
    }

    /// Also takes out what others added to an album of the user's.
    pub fn remove_from_album(&self, album: String, keys: Vec<i64>) -> Result<AlbumChange, Problem> {
        self.ask(|library| library.remove_from_album(&album, &keys)).map(AlbumChange::from)
    }

    pub fn undo_in_album(&self, undo: String) -> Result<(), Problem> {
        self.ask(|library| library.undo_in_album(&undo))
    }

    /// Has an album of the user's shown by this photo, or without one by the photo the server picks.
    pub fn set_album_cover(&self, album: String, key: Option<i64>) -> Result<(), Problem> {
        self.ask(|library| library.set_album_cover(&album, key))
    }
}
