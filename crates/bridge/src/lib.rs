//! The library as the C++ app sees it. Types are flattened to what `cxx` can carry: options
//! become empty values and scopes a kind with an id.

use std::iter;
use std::path::PathBuf;
use std::ptr;

use elea_library::masks::MaskName;
use elea_library::{
    AlbumCriteria, Amounts, Base, FieldChange, KeywordsMatch, Lut, MAX_TILT, Mask, MaskLayer, Projection, Retouching,
    SearchFilters, Space, Subjects, Tilt,
};

use criteria::{criteria_are_set, new_criteria};
use eyes::{EyeAnswer, EyeTask, EyeTool, most_eyes, new_eye_tool};
use improvements::{Improvable, improvements_of, no_improvable};
use masks::{
    MaskArea, Stroke, brush_radius, most_mask_shapes, most_masks, most_shapes, new_tolerance, number, subject_kind,
};
use persons::{FoundPersons, new_found_persons};
use spots::{SpotAnswer, SpotSearch, SpotTool, most_spots, new_spot_tool};
use text::{TextSheet, new_text_sheet, place_codes, read_code};
use versions::{CopiedVersions, PhotoState, PhotoStates, new_copied_versions, original_state, photo_states_of};

mod contents;
mod criteria;
mod eyes;
mod improvements;
mod labels;
mod masks;
mod persons;
mod spots;
mod text;
mod trims;
mod versions;

#[cxx::bridge(namespace = "elea::bridge")]
mod ffi {
    struct AssetRow {
        key: i64,
        local_time: i64,
        /// Seconds since 1970 as `local_time`, by which the scope puts it into a month.
        placed_time: i64,
        ratio: f32,
        color: u32,
        flags: u32,
        duration_ms: u32,
        /// Changes when the asset's thumbnail and preview do.
        version: u32,
        /// Assets of the stack this one stands for; 0 when it stands for itself.
        stack: u32,
    }

    /// The photos a scope shows of a stack, the earliest first; none for an asset shown on its own.
    struct Stack {
        photos: Vec<AssetRow>,
        /// Key of the photo that stands for the stack where it is shown; -1 when the scope does not show it.
        key_photo: i64,
    }

    /// RGBA pixels; empty when there is no image.
    struct Image {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    }

    /// An asset's image and the version of the rendition it was made from, as `AssetRow::version` names it.
    struct Rendition {
        image: Image,
        version: u32,
        /// It is the best there is until the one asked for can be had.
        stands_in: bool,
    }

    #[repr(u32)]
    enum ServerKind {
        Immich,
        Elea,
    }

    struct Account {
        signed_in: bool,
        kind: ServerKind,
        server: String,
        user_name: String,
        /// The email address on Immich, the username on Elea.
        login: String,
        read_only: bool,
        /// Immich's colour for the initials, such as "purple"; may be empty.
        avatar_color: String,
        /// Changes with the profile picture; empty without one.
        picture: String,
        /// Without a trash the server deletes trashed assets for good.
        keeps_trash: bool,
        /// What an Elea server draws of an edit: from 1 on texture, clarity, dehazing and the vignette, from
        /// 2 on grain, from 6 on sharpness and noise reduction.
        editing: u32,
        draws_perspective: bool,
        draws_masks: bool,
        /// Whether it draws the colour ranges of masks.
        draws_mask_colours: bool,
        /// Whether it knows masks of several shapes, and ranges that leave everything but what they say.
        draws_mask_shapes: bool,
        draws_spots: bool,
        draws_eyes: bool,
        /// It keeps states of photos under names.
        keeps_versions: bool,
        trims_videos: bool,
        /// It searches by stars and keywords, and takes no stars and all of several keywords as criteria.
        filters_labels: bool,
        /// Links to albums give the originals only if they are told to.
        chooses_link_files: bool,
        /// Whether it makes copies to pass on.
        makes_copies: bool,
        /// The same of several versions of a photo.
        copies_versions: bool,
        /// Whether it finds the subject of a photo for masks of that, its sky, and each person in it.
        finds_subjects: bool,
        finds_sky: bool,
        finds_persons: bool,
        /// Whether it does not though the user could have it do so.
        misses_subjects: bool,
        misses_sky: bool,
        misses_persons: bool,
        /// The server signed the install out; the library stays until the user signs in again.
        expired: bool,
    }

    /// Which of the user's libraries timelines show.
    #[repr(u32)]
    enum LibraryFilter {
        All,
        Personal,
        Shared,
    }

    #[derive(Default)]
    /// Where an asset is kept: nothing is `known` for an asset of an Immich server; the names are empty when unknown.
    struct Origin {
        known: bool,
        shared: bool,
        library_name: String,
        contributor: String,
    }

    /// Which libraries some assets are in, and whether someone else added some of the shared ones.
    struct Whereabouts {
        personal: bool,
        shared: bool,
        others: bool,
    }

    struct Member {
        name: String,
        is_user: bool,
    }

    /// An invitation of `user` into the shared library.
    struct Invitation {
        id: String,
        user: String,
        invited_by: String,
        /// Seconds since 1970.
        created_at: i64,
    }

    /// New photos and videos of the user that match go into the shared library.
    #[derive(Clone, Copy)]
    struct SharingRule {
        has_start: bool,
        /// Only what was taken on or after this Julian day; meaningful only when `has_start` is set.
        start_day: i32,
        camera_only: bool,
    }

    /// The shared library and the user's part in it.
    struct Household {
        /// Without it `name` and `members` are empty.
        member: bool,
        name: String,
        members: Vec<Member>,
        /// Invitations to the user, and those of others that wait for their answer.
        received: Vec<Invitation>,
        sent: Vec<Invitation>,
        /// Whether the server said yet which rules there are.
        rules_known: bool,
        rules: Vec<SharingRule>,
    }

    struct Person {
        id: String,
        name: String,
    }

    /// The people are meaningful only when `error` is `None`.
    struct PeopleResult {
        error: ErrorKind,
        message: String,
        people: Vec<Person>,
    }

    /// Somebody an album is shared with.
    #[derive(Clone)]
    struct AlbumMember {
        id: String,
        name: String,
        is_user: bool,
        can_add: bool,
        /// The assets they added, which leave the album with them.
        count: u32,
    }

    /// Whom an album is shared with; meaningful only when `error` is `None`.
    struct AlbumSharing {
        error: ErrorKind,
        message: String,
        owner: Member,
        /// By name.
        members: Vec<AlbumMember>,
        allows_downloads: bool,
        /// Whether the user can share the album with more people.
        shareable: bool,
    }

    /// What people without an account do through a link.
    #[derive(Clone, Copy)]
    #[repr(u32)]
    enum LinkAccess {
        View,
        ViewAndAdd,
        Add,
    }

    /// A link to an album; times are in seconds since 1970.
    struct AlbumLink {
        id: String,
        /// Empty for none.
        label: String,
        created_at: i64,
        expires: bool,
        /// Meaningful only when `expires`.
        expires_at: i64,
        has_password: bool,
        allows_downloads: bool,
        gives_originals: bool,
        access: LinkAccess,
    }

    /// The links to an album; meaningful only when `error` is `None`.
    struct AlbumLinksResult {
        error: ErrorKind,
        message: String,
        /// The newest first.
        links: Vec<AlbumLink>,
        /// Whether the user can make more.
        shareable: bool,
        /// Whether the server said that guests can add nothing.
        refuses_guests: bool,
    }

    /// A link to make.
    struct NewAlbumLink {
        /// Empty for none.
        label: String,
        expires: bool,
        /// In seconds since 1970; meaningful only when `expires`.
        expires_at: i64,
        /// Empty for none.
        password: String,
        allows_downloads: bool,
        /// Only where the account `chooses_link_files`.
        gives_originals: bool,
        /// Needed for a smart album.
        accepts_future_photos: bool,
        access: LinkAccess,
    }

    /// What to change about a link; what `changes_` does not name stays as it is.
    struct AlbumLinkChange {
        changes_label: bool,
        /// Empty for none.
        label: String,
        changes_expiry: bool,
        expires: bool,
        /// In seconds since 1970; meaningful only when `expires`.
        expires_at: i64,
        changes_password: bool,
        /// Empty for none.
        password: String,
        changes_downloads: bool,
        allows_downloads: bool,
        /// Only where the account `chooses_link_files`.
        changes_originals: bool,
        gives_originals: bool,
        changes_access: bool,
        access: LinkAccess,
    }

    /// The address is empty unless `error` is `None`.
    struct CreatedLink {
        error: ErrorKind,
        message: String,
        address: String,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum RuleScope {
        All,
        Personal,
        Shared,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum RuleTime {
        Any,
        Year,
        Dates,
        Last,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum RuleKind {
        Any,
        Photos,
        Videos,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum Criterion {
        Scope,
        People,
        WithoutPeople,
        Time,
        Places,
        WithoutPlaces,
        Kind,
        Favourites,
        Cameras,
        Contributors,
        Albums,
        Collection,
        Rating,
        Keywords,
    }

    /// The criteria of a smart album. The lists hold ids, as `RuleChoices` names them.
    #[derive(Clone, PartialEq)]
    struct AlbumCriteria {
        /// What the server said, also what this version does not know.
        json: String,
        /// They named somebody or something that is gone.
        lacks_something: bool,
        /// There are more than this version knows.
        has_unknown: bool,
        /// They are in a form this version cannot change.
        newer: bool,
        /// Those that say something this version cannot read; the fields have nothing of them.
        unreadable: Vec<Criterion>,
        scope: RuleScope,
        people: Vec<String>,
        /// A photo with any of the people is enough.
        any_person: bool,
        without_people: Vec<String>,
        time: RuleTime,
        /// Meaningful for `Year`.
        year: i32,
        /// The days are Julian days, meaningful for `Dates`; one of them may be missing.
        has_first_day: bool,
        first_day: i32,
        has_last_day: bool,
        last_day: i32,
        /// So many months or days, meaningful for `Last`.
        count: u32,
        in_months: bool,
        places: Vec<String>,
        without_places: Vec<String>,
        kind: RuleKind,
        favourites: bool,
        cameras: Vec<String>,
        contributors: Vec<String>,
        albums: Vec<String>,
        /// The key of a collection; empty for none.
        collection: String,
        /// At least so many, 0 for any.
        stars: u8,
        /// Without any, which `stars` then does not say.
        unrated: bool,
        keywords: Vec<String>,
        /// All of the keywords instead of at least one.
        all_keywords: bool,
    }

    /// The criteria are meaningful only when `error` is `None`.
    struct CriteriaResult {
        error: ErrorKind,
        message: String,
        criteria: AlbumCriteria,
    }

    struct RulePlace {
        id: String,
        /// In the language asked for; `region` may be empty.
        city: String,
        region: String,
        country_code: String,
        /// What city and region are called in every language.
        names: Vec<String>,
    }

    /// `make` may be empty.
    struct RuleCamera {
        id: String,
        make: String,
        model: String,
    }

    /// What criteria can name beside albums; meaningful only when `error` is `None`.
    struct RuleChoices {
        error: ErrorKind,
        message: String,
        people: Vec<PersonSummary>,
        places: Vec<RulePlace>,
        cameras: Vec<RuleCamera>,
        users: Vec<Person>,
        keywords: Vec<String>,
    }

    /// How many assets meet the criteria, and the keys of the newest; meaningful only when `error` is `None`.
    struct CriteriaPreview {
        error: ErrorKind,
        message: String,
        count: u32,
        newest: Vec<i64>,
    }

    #[repr(u32)]
    enum ScopeKind {
        Library,
        Favorites,
        Collection,
        Archive,
        Trash,
        Album,
        Person,
        Place,
        Trip,
        Memory,
        Search,
        Notice,
        Hidden,
        /// `id` is `waiting` or `refused`.
        Guests,
    }

    /// What the user decides about files of guests.
    #[repr(u32)]
    enum GuestDecision {
        Accept,
        Refuse,
        Restore,
        Delete,
    }

    #[repr(u32)]
    enum GuestFileState {
        /// The server still looks at it.
        Checking,
        Ready,
        /// It cannot be taken.
        Unreadable,
    }

    /// What the user has already.
    #[repr(u32)]
    enum GuestDuplicate {
        None,
        Same,
        Similar,
        SameInTrash,
        SimilarInTrash,
    }

    /// How much of what guests sent there is to decide about; the rest is meaningful only when the server `is_known` to
    /// say so.
    struct GuestSummary {
        is_known: bool,
        /// Whether an admin lets links take files of guests.
        enabled: bool,
        waiting: u32,
        /// Those that can still be taken back.
        refused: u32,
    }

    /// What one guest sent in one go.
    struct GuestBatch {
        id: String,
        /// What the guest calls themselves, which can be anything.
        guest: String,
        /// Seconds since 1970.
        sent_at: i64,
        /// The album is gone when it is not set, and the files only go to the library.
        has_album: bool,
        album: String,
        /// The user's note on the link, or empty.
        link: String,
    }

    struct GuestFile {
        key: i64,
        id: String,
        /// The index of its batch in the list.
        batch: usize,
        state: GuestFileState,
        is_video: bool,
        /// 0 when it is not known.
        duration_ms: u64,
        /// When the server deletes it unless the user decides otherwise, in seconds since 1970.
        deleted_at: i64,
        duplicate: GuestDuplicate,
    }

    struct GuestList {
        /// The latest batch first.
        files: Vec<GuestFile>,
        batches: Vec<GuestBatch>,
        /// Whether the server told at all.
        is_known: bool,
        /// Whether nothing says that the server has others by now.
        is_current: bool,
    }

    #[repr(u32)]
    enum HiddenAction {
        Unhide,
        Trash,
        Restore,
        Delete,
    }

    /// Photos were hidden, and `undo` takes that back when it is handed to `undo_hiding`.
    struct Hiding {
        error: ErrorKind,
        message: String,
        undo: String,
    }

    /// How many more photos the stacks take along, how many the others go on seeing in the shared library and how many
    /// disappear for them from albums and links; meaningful only when `error` is `None`.
    struct HidingFacts {
        error: ErrorKind,
        message: String,
        along: u32,
        shared: u32,
        leaving_albums: u32,
    }

    #[repr(u32)]
    enum AlbumOrder {
        Oldest,
        Newest,
        Added,
    }

    #[repr(u32)]
    enum AlbumRole {
        /// Made it: names, shares and deletes it, and takes any photo out.
        Owner,
        /// Adds photos and takes out those they added.
        Contributor,
        Viewer,
    }

    /// `cover` is -1 when it cannot be shown; `start` and `end` are meaningful only when `has_start` and `has_end`.
    struct AlbumSummary {
        id: String,
        name: String,
        count: u32,
        cover: i64,
        /// Somebody chose the cover, not the server.
        cover_chosen: bool,
        has_start: bool,
        start: i64,
        has_end: bool,
        end: i64,
        /// Others see it as well, or it is somebody else's.
        shared: bool,
        role: AlbumRole,
        /// The name of whose it is; empty if that is the user.
        owner: String,
        /// With how many people the owner shares it; 0 on Immich, which only says whether it is shared.
        members: u32,
        smart: bool,
        /// Something in the criteria of the user's own smart album is gone.
        lacks_criteria: bool,
        /// What is in it is known here.
        read: bool,
    }

    /// What an album says about an asset in it; nothing unless `known`. `taken_at` is the local wall clock read as UTC,
    /// `width` and `height` are 0 when nobody knows.
    #[derive(Default)]
    struct AlbumEntry {
        known: bool,
        /// The user sees it through the album alone.
        album_only: bool,
        /// Empty if that was the user, or nobody has told.
        added_by: String,
        dated: bool,
        taken_at: i64,
        width: u32,
        height: u32,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum CollectionsState {
        Known,
        /// The library has yet to fetch where some photos belong.
        Incomplete,
        /// The server is too old to say where photos belong.
        Untold,
    }

    struct Collections {
        state: CollectionsState,
        /// Whether the server recognises what photos show, as far as it has told.
        tells_contents: bool,
        /// Whether everything the server has is here. Before that, one that holds nothing may yet hold something.
        complete: bool,
        /// Those that hold something, in the order they are listed in; empty unless they are known.
        all: Vec<CollectionSummary>,
    }

    struct CollectionSummary {
        /// Its key on the server.
        id: String,
        count: u32,
        cover: i64,
    }

    /// An unbroken run of photos and videos away from home, which the server found.
    struct Trip {
        id: String,
        /// What the user called it; empty if they did not.
        name: String,
        hidden: bool,
        /// The city or region with most of it, or else the codes of its countries; both are empty when nobody knows.
        place: String,
        countries: Vec<String>,
        /// When the first and the last of it was taken, as the local wall clock read as UTC.
        from: i64,
        to: i64,
        count: u32,
        /// The newest.
        cover: i64,
    }

    struct FavoritesSummary {
        count: u32,
        /// The newest; meaningless when there are none.
        cover: i64,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum PinKind {
        Favorites,
        /// The page of all places.
        Places,
        Collection,
        Album,
        Person,
        Place,
        Trip,
    }

    struct Pin {
        kind: PinKind,
        /// The key of a collection, the id of an album, a person or a trip, or the city of a place; empty for the others.
        id: String,
    }

    struct Pins {
        /// Whether the server is known to have pins.
        offered: bool,
        all: Vec<Pin>,
    }

    /// What a server recognises in a photo and the user can correct.
    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum PhotoContent {
        Document,
        Receipt,
        Handwriting,
        Illustration,
    }

    struct PhotoContents {
        /// Whether it can be told and corrected: not of a video, nor on a server that recognises nothing.
        known: bool,
        all: Vec<PhotoContent>,
    }

    #[repr(u32)]
    enum RecognitionState {
        /// Turned off with the smart search. What was found stays.
        Off,
        ModelMissing,
        Unavailable,
        Working,
        Complete,
    }

    /// How many of the photos the server looked at.
    struct Recognition {
        state: RecognitionState,
        read: u64,
        total: u64,
    }

    /// The stars and keywords of a photo.
    struct PhotoLabels {
        /// Whether the server has any and they can be changed; the rest is meaningful only then.
        known: bool,
        /// 0 for none.
        stars: u8,
        keywords: Vec<String>,
    }

    /// What some photos have for stars and keywords, together.
    struct LabelShares {
        /// How many there are, of those that can be changed.
        photos: u32,
        /// The most stars first, and those without any last.
        stars: Vec<StarsShare>,
        /// In alphabetical order.
        keywords: Vec<KeywordShare>,
    }

    /// So many photos have these stars, 0 for none.
    struct StarsShare {
        stars: u8,
        count: u32,
    }

    /// So many photos have this keyword.
    struct KeywordShare {
        name: String,
        count: u32,
    }

    /// What to change about the stars and keywords of photos. What it does not name stays.
    struct LabelChange {
        /// Whether all are to have `stars`, 0 for none.
        rates: bool,
        stars: u8,
        add: Vec<String>,
        remove: Vec<String>,
    }

    /// `back` photos have again what they had; `kept` were changed since or are gone, and stay as they are.
    struct LabelsRestored {
        error: ErrorKind,
        message: String,
        back: u32,
        kept: u32,
    }

    /// A keyword as it is written and as it is compared; both empty for a text that cannot be one.
    struct Keyword {
        name: String,
        key: String,
    }

    /// The rest is meaningful only when `error` is `None`, and what is recognised only by a server that does.
    struct CollectionProgress {
        error: ErrorKind,
        message: String,
        recognises: bool,
        contents: Recognition,
        qr_codes: Recognition,
    }

    struct PersonSummary {
        id: String,
        name: String,
        favorite: bool,
        hidden: bool,
        /// Of the shared library.
        shared: bool,
        count: u32,
        /// The face to show; empty without one.
        cover: String,
    }

    /// `person_id` and `name` are empty while nobody knows whose it is, and the name of someone nobody named.
    struct Face {
        id: String,
        person_id: String,
        name: String,
        place: FacePlace,
        /// Whether a user drew it, as far as this device knows; `Details.drawn` knows of all.
        drawn: bool,
    }

    /// In fractions of the picture shown, from its left upper corner.
    struct FacePlace {
        left: f64,
        top: f64,
        width: f64,
        height: f64,
    }

    /// `geometry` names the picture the places are in, to be handed back with a frame; empty for the photo as its file
    /// is. No frame can be drawn or moved while the server has still to draw the picture.
    struct PhotoFaces {
        geometry: String,
        takes_frames: bool,
        faces: Vec<Face>,
    }

    /// The faces a decision is about: those with these ids or, when there are none, those of `person` in the photos
    /// with these keys and in the rest of their stacks.
    struct FaceChoice {
        faces: Vec<String>,
        person: String,
        keys: Vec<i64>,
    }

    /// `undo` takes the decision back when it is handed to `undo_people_edit`; empty when there is nothing to undo.
    struct PeopleEdit {
        error: ErrorKind,
        message: String,
        undo: String,
    }

    /// Whether an asset shows another picture than its file and how far that is.
    #[repr(u32)]
    enum EditStatus {
        None,
        Ready,
        /// The server has still to draw it.
        Pending,
        /// The server could not draw it, so the photo shows as before.
        Failed,
    }

    struct EditSummary {
        status: EditStatus,
        /// Only a later version can edit it further.
        later: bool,
        /// Whether what it shows is drawn already, here or by the server.
        shown: bool,
    }

    /// `count` photos show differently now, or are recognised as something else; `undo` takes that back when it is
    /// handed to `undo_edits`, `undo_contents` or `undo_labels`, and is empty when there is nothing to undo.
    struct PhotosEdited {
        error: ErrorKind,
        message: String,
        count: u32,
        undo: String,
    }

    /// What a player gets of a video, and what of that it is to show, in milliseconds of the whole.
    struct VideoExtent {
        start_ms: u64,
        /// 0 when everything the server gives is to be shown.
        end_ms: u64,
        /// Names the video of the part alone, which begins at `start_ms`; empty while the player has to keep to the
        /// part itself.
        made: String,
        /// All of the video is asked for, although the server may know a part.
        is_whole: bool,
    }

    /// Whether a video shows only a part of itself, and how far the server is with the video of that part, which is all
    /// that others get.
    #[repr(u32)]
    enum TrimState {
        None,
        Pending,
        Ready,
        Failed,
    }

    /// In milliseconds of the whole; the part is meaningful unless `state` is `None`.
    struct Trimming {
        /// 0 while the server has not said.
        whole_ms: u64,
        state: TrimState,
        start_ms: u64,
        end_ms: u64,
        /// How much later than chosen the file of the part begins.
        delay_ms: u64,
    }

    #[repr(u32)]
    enum TrimStep {
        Trimmed,
        Reset,
        Undone,
        /// From a duplicate that was merged into the video.
        TakenOver,
    }

    struct TrimVersion {
        id: i64,
        step: TrimStep,
        /// Empty when they have left.
        author: String,
        /// Seconds since 1970.
        created_at: i64,
        start_ms: u64,
        /// 0 for all of the video.
        end_ms: u64,
        is_undone: bool,
    }

    /// The oldest first.
    struct TrimHistory {
        error: ErrorKind,
        message: String,
        versions: Vec<TrimVersion>,
    }

    /// Which of some assets a style can be laid on, and how many it cannot: videos, photos with an edit only a later
    /// version can draw, and `others`, which the user sees through an album alone.
    struct StylablePhotos {
        photos: Vec<i64>,
        videos: u32,
        later: u32,
        others: u32,
    }

    /// What came of laying a style over photos: nothing when it was stopped before.
    struct PhotosStyled {
        edited: PhotosEdited,
        missed: Vec<MissedPhoto>,
    }

    /// A photo a style could not be fitted to, which is as it was.
    struct MissedPhoto {
        key: i64,
        problem: FittingProblem,
    }

    /// `count` assets came into the album or went; `undo` takes that back when it is handed to `undo_in_album`, and is
    /// empty when there is nothing to undo.
    struct AlbumChanged {
        error: ErrorKind,
        message: String,
        count: u32,
        undo: String,
    }

    /// `id` names the new album.
    struct AlbumCreated {
        error: ErrorKind,
        message: String,
        id: String,
    }

    /// In parts of a picture, or a point of a curve.
    #[derive(PartialEq)]
    struct Spot {
        x: f64,
        y: f64,
    }

    /// In whole pixels of a photo; the right and the bottom are the first beside it.
    #[derive(Clone, Copy)]
    struct PhotoPart {
        left: u32,
        top: u32,
        right: u32,
        bottom: u32,
    }

    /// Which picture of a photo there is from before it was edited: `Library::original` when `unedited`, and
    /// `Library::untouched` of this MIME type where it came with an edit made elsewhere, else empty. The matrix, row by
    /// row, tells for each point of the picture shown which one of these it is, in parts of them.
    struct Originals {
        unedited: bool,
        untouched: String,
        map: [f64; 9],
    }

    /// The bytes of a file and its MIME type, which may be empty.
    struct File {
        bytes: Vec<u8>,
        mime_type: String,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    #[repr(u32)]
    enum FullSizeState {
        Ready,
        /// The server is making it: it can be asked for again in a moment.
        Making,
        /// The server has yet to draw the edit of the photo.
        NotDrawn,
        Failed,
    }

    /// The keys mean something only when `error` is `None`.
    struct NearbyPhotos {
        error: ErrorKind,
        message: String,
        keys: Vec<i64>,
    }

    /// In pixels; 0 when it is not known.
    struct PhotoSize {
        width: u32,
        height: u32,
    }

    /// A photo with all its pixels as a file; `error` says why it failed.
    struct FullSize {
        state: FullSizeState,
        error: ErrorKind,
        file: Vec<u8>,
    }

    #[repr(u32)]
    enum CropRatio {
        Free,
        /// That of the photo.
        Original,
        Square,
        FourToThree,
        ThreeToTwo,
        SixteenToNine,
    }

    /// What came of levelling a photo by its lines.
    #[repr(u32)]
    enum Levelling {
        Changed,
        /// It was so already.
        Level,
        /// Nothing in it tells.
        Unclear,
    }

    /// What came of picking something in a photo.
    #[repr(u32)]
    enum Pick {
        Done,
        TooBright,
        TooDark,
        /// White balance does not reach that far.
        TooColourful,
        /// There is no photo.
        Beside,
    }

    /// The colour ranges that change something in a photo, by their indices: the one that does so the most, and maybe
    /// another one beside it. -1 for none, both where there is no colour.
    struct AimedRanges {
        range: i32,
        beside: i32,
    }

    /// A number of an edit, most of them of light and colour. Those of a range and of a tone go with an index: the
    /// ranges in the order of their hues from red, the tones as dark, middle, light and all.
    #[repr(u32)]
    enum LightSetting {
        Exposure,
        Contrast,
        Highlights,
        Shadows,
        Whites,
        Blacks,
        EvenLight,
        Temperature,
        Tint,
        Vibrance,
        Saturation,
        Texture,
        Clarity,
        Dehaze,
        Sharpness,
        SharpnessRadius,
        SharpnessProtection,
        Noise,
        ColorNoise,
        Vignette,
        VignetteMidpoint,
        VignetteFeather,
        VignetteRoundness,
        Grain,
        GrainSize,
        GrainRoughness,
        RangeHue,
        RangeSaturation,
        RangeLuminance,
        ToneHue,
        ToneSaturation,
        ToneLuminance,
        Balance,
        Blending,
        /// Of the style.
        Strength,
        /// Of the perspective, as the photo is shown.
        TiltVertical,
        TiltHorizontal,
    }

    #[repr(u32)]
    enum MaskKind {
        Gradient,
        Circle,
        Brush,
        Subject,
        /// All around the subject.
        Background,
        Sky,
        /// Everything but the sky.
        AroundSky,
        /// One of the persons in the photo.
        Person,
        /// Everything but one of them.
        AroundPerson,
        /// All persons in the photo together.
        Everyone,
        /// Everything but them.
        AroundEveryone,
    }

    /// What the server finds in a photo for masks.
    #[repr(u32)]
    enum SubjectKind {
        Subject,
        Sky,
    }

    /// What a further shape does to those before it.
    #[repr(u32)]
    enum MaskJoining {
        Add,
        Subtract,
        Within,
    }

    /// What is in the way of a further mask or shape: nothing, that there are as many masks as can be, that this one has
    /// as many shapes as it can, or that all of them together have. For one of something found also that the masks are of
    /// as many selections as they can and of none of its kind, or that this one is of another.
    #[repr(u32)]
    enum MaskFull {
        Nothing,
        Masks,
        Parts,
        Shapes,
        Subjects,
        OtherSubject,
    }

    struct MaskRoom {
        mask: MaskFull,
        subject: MaskFull,
        sky: MaskFull,
        person: MaskFull,
        /// For a further shape of the mask that was asked about.
        shape: MaskFull,
        shape_of_subject: MaskFull,
        shape_of_sky: MaskFull,
        shape_of_person: MaskFull,
        /// For a copy of it.
        copy: MaskFull,
    }

    /// One shape of a mask by both their places. The first is that of the mask itself.
    #[derive(Clone, Copy)]
    struct ShapePlace {
        mask: u32,
        shape: u32,
    }

    /// A shape of a mask. What it is called is what it does and its kind, and its number among those that are called the
    /// same, or 0 when no other is.
    struct ShapeSummary {
        kind: MaskKind,
        /// Not for the first, which there is nothing before.
        joining: MaskJoining,
        number: u32,
        /// Whether it stands for what is all around it.
        is_around: bool,
        /// How far its circle is turned, clockwise in degrees.
        angle: f64,
    }

    /// What a mask is dragged by: all of it, an end of its gradient, a side or the whole edge of its circle, or what
    /// turns that.
    #[repr(u32)]
    enum MaskGrip {
        Whole,
        From,
        To,
        Width,
        Height,
        Edge,
        Turn,
    }

    /// A mask of a photo. Its name is its kind and its number among those of that kind, from 1 on.
    struct MaskSummary {
        kind: MaskKind,
        number: u32,
        inverted: bool,
        /// How bright the photo is where the mask is, from 0 to 100, which is all of it.
        low: f64,
        high: f64,
        /// Whether it is everywhere but there.
        but_range: bool,
        /// Whether it is only where the photo has a colour.
        has_colour: bool,
        /// What that looks like, red, green and blue, and how different others may be, from 0 to 100.
        colour: [u8; 3],
        tolerance: f64,
        /// Whether it is everywhere but where the photo has that.
        but_colour: bool,
        /// How many it has.
        shapes: u32,
        /// Whether one of them is of a person, as all further ones of persons then are.
        is_of_person: bool,
    }

    /// Somebody who can be chosen for a mask.
    struct PlacedPerson {
        /// The index among those that were found.
        person: u32,
        /// Whether the masks can be of them, too.
        is_free: bool,
        /// Where their middle is between the left and the right of the frame, from 0 to 1.
        across: f64,
        /// What a small picture shows of them, in pixels of the frame.
        left: f64,
        top: f64,
        width: f64,
        height: f64,
        /// A place on them for their letter, unless they are nowhere.
        has_letter: bool,
        x: f64,
        y: f64,
    }

    /// How a mask lies in the frame of the crop.
    struct MaskOutline {
        /// Its middle and what it is dragged by: the two ends of a gradient, else the left, right, lower and upper side
        /// of a circle. Empty for strokes alone.
        grips: Vec<Spot>,
        /// Of a gradient the ends of three lines across it, through each of its grips. Of a circle its edge, and then
        /// the line within which all of it is, in as many points each.
        lines: Vec<Spot>,
    }

    /// From point to point.
    struct Line {
        points: Vec<Spot>,
    }

    /// What there is to say about what was done to the spots of a photo last: what one shows may not fit, nothing in
    /// the photo fits, or it takes no more of them.
    #[repr(u32)]
    enum SpotNotice {
        Nothing,
        Poor,
        NoPatch,
        Full,
    }

    /// What a pointer would take hold of: what the crop leaves out, the photo, the mark of a spot or an eye, or the chosen
    /// spot or what that shows.
    #[repr(u32)]
    enum Under {
        Outside,
        Photo,
        Mark,
        Chosen,
        Source,
    }

    /// Where a spot is marked and where the middle of what it shows is, unless the crop leaves it out.
    struct SpotPlace {
        is_seen: bool,
        x: f64,
        y: f64,
        source_x: f64,
        source_y: f64,
    }

    /// A stroke and what it covers.
    struct SpotTrail {
        points: Vec<Spot>,
        width: f64,
        outline: Vec<Line>,
    }

    /// What is to be seen of spots, in pixels of the frame.
    struct SpotMarks {
        places: Vec<SpotPlace>,
        /// Around the chosen spot.
        outline: Vec<Line>,
        /// Around what it shows; nothing while that is yet to be found.
        source: Vec<Line>,
        /// Whether something for the chosen spot is being looked for or it is being dragged.
        is_changing: bool,
        /// The strokes that become spots once something for them is found.
        searched: Vec<SpotTrail>,
        /// The one that is being drawn, if any.
        drawn: Vec<SpotTrail>,
    }

    /// What there is to say about what was done to the red eyes of a photo last: no pupil is there, or it takes no more.
    #[repr(u32)]
    enum EyeNotice {
        Nothing,
        NoPupil,
        Full,
    }

    /// A ring over the photo in pixels of the frame, unless the crop leaves out what is in its middle.
    struct EyeMark {
        is_seen: bool,
        x: f64,
        y: f64,
        radius: f64,
    }

    /// What is to be seen of eyes.
    struct EyeMarks {
        eyes: Vec<EyeMark>,
        /// Where pupils are being looked for.
        searched: Vec<EyeMark>,
    }

    /// How a brush paints. The size is 1 to 100, the softness in percent.
    struct Brush {
        size: f64,
        softness: f64,
        erases: bool,
    }

    /// Which channels a tone curve bends.
    #[repr(u32)]
    enum CurveChannel {
        All,
        Red,
        Green,
        Blue,
    }

    /// Settings that are taken back together.
    #[repr(u32)]
    enum LightSection {
        Curves,
        Ranges,
        Grading,
    }

    /// How far a setting goes and where it changes nothing.
    struct Limits {
        least: f64,
        greatest: f64,
        neutral: f64,
    }

    /// What an editor shows. The crop is in pixels of the photo after its quarter turns, as the frame is.
    struct EditorState {
        /// Of the photo as displayed.
        width: f64,
        height: f64,
        /// The matrix, row by row, from its pixels to where they show in the frame.
        placing: [f64; 9],
        straighten: f64,
        frame_width: f64,
        frame_height: f64,
        crop_left: f64,
        crop_top: f64,
        crop_width: f64,
        crop_height: f64,
        /// The whole pixels the server will cut out.
        pixel_width: u32,
        pixel_height: u32,
        ratio: CropRatio,
        upright: bool,
        has_orientation: bool,
        /// Whether the photo shows as its file is.
        plain: bool,
        /// Whether closing would lose something.
        unsaved: bool,
        can_undo: bool,
        can_redo: bool,
    }

    /// `editor` and `room` are meaningful only when `error` is `None`.
    struct OpenedEditor {
        error: ErrorKind,
        message: String,
        editor: Box<Editor>,
        room: Box<Darkroom>,
    }

    #[repr(u32)]
    enum WideState {
        Ready,
        /// To be asked for again in a moment.
        Making,
        /// There is none.
        None,
    }

    /// `room` is meaningful only when `state` is `Ready`.
    struct WideRoom {
        state: WideState,
        room: Box<Darkroom>,
    }

    #[repr(u32)]
    enum LightState {
        Ready,
        /// To be asked for again in a moment.
        Making,
        /// What there was of it still is.
        Same,
        /// There is none any more, also for an edit that started from it.
        Refused,
        /// The server was out of reach.
        Unknown,
    }

    /// `light` is something only when `state` is `Ready`.
    struct LightBehind {
        state: LightState,
        light: Box<SensorLight>,
    }

    #[repr(u32)]
    enum SubjectState {
        Found,
        /// Nothing in the photo stands out from the rest, or it has no sky.
        NothingClear,
        Stopped,
        Failed,
    }

    /// `subject` is something only when `state` is `Found`, and `error` when it is `Failed`.
    struct SubjectAnswer {
        state: SubjectState,
        error: ErrorKind,
        subject: Box<FoundSubject>,
    }

    /// The same for the persons, who may be none when `state` is `Found`. It never is `NothingClear`.
    struct PersonsAnswer {
        state: SubjectState,
        error: ErrorKind,
        persons: Box<FoundPersons>,
    }

    /// What a preset sets that is not drawn as the program it is from would.
    #[repr(u32)]
    enum PresetNoteKind {
        Profile,
        LookTable,
        OldProcess,
        WhiteBalance,
        Automatic,
        Masks,
        PointColor,
        Calibration,
        Texture,
        Clarity,
        Dehaze,
        Sharpening,
        NoiseReduction,
        Grain,
        Vignette,
        LensCorrection,
        LensBlur,
        Transform,
        Crop,
        Hdr,
        ParametricCurve,
        Other,
    }

    /// `detail` may be empty.
    struct PresetNote {
        kind: PresetNoteKind,
        detail: String,
    }

    /// Something that can be laid on a photo: the correction, a built-in look or a preset of the user.
    struct StyleOffer {
        id: String,
        /// The key of a built-in look, else empty.
        look: String,
        /// Of a preset, else empty.
        name: String,
        /// Empty for a preset without one.
        group: String,
        notes: Vec<PresetNote>,
    }

    /// The style in the light and colour of a photo. The rest is meaningful only when there `is_any`.
    struct LaidStyle {
        /// The id of the offer it is; empty when it is none of them.
        offer: String,
        name: StyleName,
        /// Whether it is laid on as it is instead of fitted to the photo.
        is_exact: bool,
        /// Not what a later version laid on in a way only it knows.
        can_change_strength: bool,
    }

    /// Why styles are not fitted to a photo, for now or at all.
    #[repr(u32)]
    enum FittingProblem {
        None,
        Offline,
        /// The server has no thumbnail of the photo yet.
        NotReady,
        Failed,
    }

    /// What can be made of the sky, the persons or the subject of a photo at a touch.
    #[repr(u32)]
    enum Improvement {
        Bluer,
        Dramatic,
        Evening,
        Brighter,
        StandOut,
        GreyAround,
    }

    /// What of a photo they are for.
    #[repr(u32)]
    enum Improved {
        Sky,
        /// All persons, one of them or what else the photo is of.
        Subject,
    }

    /// Why one does not suit a photo, as `elea_library::Unsuited` has it.
    #[repr(u32)]
    enum Unsuited {
        Nothing,
        White,
        Dark,
        Glowing,
        NoBlue,
        NoClouds,
        OnlyBlue,
        Greenish,
        Alone,
        Colourless,
    }

    /// How strong one begins in a photo, 1 to 100; 0 when it is `unsuited`.
    struct ImprovementStart {
        improvement: Improvement,
        strength: u32,
        unsuited: Unsuited,
    }

    /// The one a photo has. With a `strength` of 0 it has none, and nothing else is meaningful.
    struct LaidImprovement {
        improvement: Improvement,
        strength: u32,
        /// The first of its masks.
        mask: u32,
        subject: Box<Improvable>,
    }

    /// Who or what gets the next one that is not for the sky.
    struct ForWhom {
        /// Nothing while that is not known, or when there is no room for anybody.
        subject: Box<Improvable>,
        /// Whether each of the persons can have it, in the order of `FoundPersons::improvable`.
        free: Vec<bool>,
        /// Whether masks that were made by hand are of as much as they can be.
        is_full: bool,
    }

    /// A photo with an improvement, which is meaningful unless it is `full`.
    struct ImprovedStage {
        full: MaskFull,
        stage: Box<Stage>,
    }

    /// What a change of a photo did, or a part of that.
    #[repr(u32)]
    enum PhraseKind {
        Nothing,
        /// Something only a later version knows.
        Unknown,
        Reset,
        Undone,
        TakenOver,
        /// Light and colour of another photo.
        Copied,
        /// Back to the version of `time`.
        Back,
        Mirrored,
        Turned,
        /// By `value` degrees.
        Straightened,
        StraightenedNot,
        /// The one there is now, as the photo is seen: `value` up and down, `across` from side to side.
        Perspective,
        PerspectiveNot,
        Cropped,
        /// To the ratio in `text`.
        CroppedTo,
        CroppedNot,
        /// The correction. For it and the styles that follow `value` is the strength.
        Correction,
        /// The built-in look with the key in `text`.
        Look,
        /// The look with the title in `text`.
        ImportedLook,
        /// The one named `text`.
        Preset,
        UnnamedPreset,
        StyleRemoved,
        /// `setting` is `value` by now.
        Amount,
        Curve,
        Ranges,
        Grading,
        /// The mask of the kind `mask` with this `number`, as all that follow.
        MaskAdded,
        MaskRemoved,
        /// What it does to `setting` is `value` by now.
        MaskAmount,
        /// Its shape, its strokes or its range.
        MaskChanged,
        /// A shape of the kind `shape` that joins the others of the mask as `joining` says.
        ShapeAdded,
        ShapeRemoved,
        /// An `improvement` of what masks of the kind `mask` are of, whose strength is `value`.
        Improved,
        ImprovementRemoved,
        /// So many spots as `number` says.
        SpotsAdded,
        SpotsRemoved,
        SpotChanged,
        /// So many eyes as `number` says.
        EyesAdded,
        EyesRemoved,
        EyeChanged,
    }

    /// Only what its kind names is meaningful.
    struct Phrase {
        kind: PhraseKind,
        text: String,
        setting: LightSetting,
        value: f64,
        across: f64,
        /// In seconds since 1970.
        time: i64,
        /// Whether a style is laid on as it is instead of fitted.
        is_exact: bool,
        /// Whether a style came with the light and colour of another photo.
        is_copied: bool,
        mask: MaskKind,
        number: u32,
        shape: MaskKind,
        joining: MaskJoining,
        improvement: Improvement,
    }

    /// The few phrases that say most of a change, and how many more there would be.
    struct Words {
        phrases: Vec<Phrase>,
        more: u32,
    }

    /// A saved edit of a photo.
    struct HistoryVersion {
        id: i64,
        words: Words,
        /// Empty when nobody knows any more.
        author: String,
        /// In seconds since 1970.
        created_at: i64,
        /// Whether it was undone since.
        is_undone: bool,
        /// What it was kept as when the history was read; empty for nothing.
        name: String,
        /// What it went through before it was saved, the last of them the version, unless that was a single step.
        steps: Vec<Words>,
    }

    /// A state of a photo that is kept under a name.
    struct KeptVersion {
        name: String,
        /// Whether it is what the photo shows.
        is_shown: bool,
    }

    /// `undo` is what `restore_version` takes; empty when there was no such version.
    struct VersionDropped {
        outcome: Outcome,
        undo: String,
    }

    /// What a style is called; all of it is empty for one that has no name, such as a preset nobody named.
    struct StyleName {
        is_any: bool,
        /// Of a preset or an imported look, else empty.
        name: String,
        /// The key of a built-in look, else empty.
        look: String,
        /// Whether light and colour are only corrected.
        is_correction: bool,
    }

    /// `history` is meaningful only when `error` is `None`.
    struct OpenedHistory {
        error: ErrorKind,
        message: String,
        history: Box<History>,
    }

    /// Texels of four numbers, row by row.
    struct Texels {
        width: u32,
        height: u32,
        values: Vec<f32>,
    }

    /// What is where in the detail of a photo.
    struct DetailMap {
        /// For areas: how their light follows from that of a pixel, how much haze is left there by both.
        areas: Texels,
        /// The fine differences in red, around 128, and how much it is skin in green.
        fine: Image,
        /// The light in the haze, red, green and blue, and how many stops the photo gets darker without it.
        haze: [f32; 4],
    }

    /// Whether the server looks for faces, whether the user may change that, and how many suggestions wait for an
    /// answer. Meaningful only when `error` is `None`.
    struct PeopleStatus {
        error: ErrorKind,
        message: String,
        enabled: bool,
        admin: bool,
        suggestions: u32,
    }

    /// Faces that may be a person's: the best looking, and how many there are in all.
    struct SuggestedFaces {
        person: PersonSummary,
        faces: Vec<String>,
        count: u32,
    }

    /// Two people who may be one.
    struct AlikePeople {
        one: PersonSummary,
        other: PersonSummary,
    }

    /// What the server is not sure about; meaningful only when `error` is `None`.
    struct PeopleSuggestions {
        error: ErrorKind,
        message: String,
        faces: Vec<SuggestedFaces>,
        alike: Vec<AlikePeople>,
    }

    /// The time on the clock where an asset was taken: seconds since 1970 as if it showed UTC. `offset` is meaningful
    /// only with `has_offset`, in seconds east of UTC.
    #[derive(Clone, Default)]
    struct Moment {
        local: i64,
        nanos: u32,
        has_offset: bool,
        offset: i32,
    }

    /// `first` and `last` are meaningful when `dated` holds anything, `offset` when all assets have it, and `original`,
    /// what the file of one alone says, when that was corrected and the file has a capture time. Meaningful only when
    /// `error` is `None`.
    struct CaptureTimes {
        error: ErrorKind,
        message: String,
        /// The assets with a capture time, the earliest first.
        dated: Vec<i64>,
        first: Moment,
        last: Moment,
        has_offset: bool,
        offset: i32,
        corrected: bool,
        has_original: bool,
        original: Moment,
    }

    #[repr(u32)]
    enum CorrectionKind {
        /// To `moment`.
        Time,
        /// By `seconds`; every asset needs a capture time.
        Shift,
        /// To `seconds` east of UTC; every asset needs a capture time.
        Offset,
        OriginalTime,
        /// To `latitude` and `longitude`.
        Location,
        NoLocation,
        OriginalLocation,
    }

    struct Correction {
        kind: CorrectionKind,
        moment: Moment,
        seconds: i64,
        latitude: f64,
        longitude: f64,
    }

    /// `count` assets were corrected, which `commands` takes back; `left_out` were not, as they are gone or in the
    /// trash, and `error` says why the others were not.
    struct Corrected {
        error: ErrorKind,
        message: String,
        commands: Vec<String>,
        count: u32,
        left_out: u32,
    }

    /// A city, town or village in the language asked for; `region` may be empty, and the country is its ISO 3166 code.
    struct FoundPlace {
        city: String,
        region: String,
        country_code: String,
        latitude: f64,
        longitude: f64,
    }

    /// `places` is meaningful only when `error` is `None`.
    struct PlacesResult {
        error: ErrorKind,
        message: String,
        places: Vec<FoundPlace>,
    }

    /// Who a face may be, for the user to say.
    #[derive(Default)]
    struct FaceSuggestion {
        face: String,
        person: String,
        name: String,
    }

    struct PlaceSummary {
        /// What tells the place apart, whatever the language.
        city: String,
        /// The city in the language asked for.
        name: String,
        /// Every name of the city, and of its region if it is known.
        city_names: Vec<String>,
        region_names: Vec<String>,
        /// Empty when unknown.
        country: String,
        /// The country as its ISO 3166 code, which an Elea server sends instead of the name; empty from Immich.
        country_code: String,
        count: u32,
        cover: i64,
        has_location: bool,
        latitude: f64,
        longitude: f64,
    }

    #[repr(u32)]
    enum MemoryKind {
        OnThisDay,
        Birthday,
        Other,
    }

    /// `person_name` is empty unless the memory is about someone; `cover` is -1 without one.
    struct MemorySummary {
        id: String,
        kind: MemoryKind,
        year: i32,
        /// Seconds since 1970, as in `elea_library::MemorySummary`.
        shown_at: i64,
        shown_from: i64,
        person_name: String,
        count: u32,
        cover: i64,
    }

    /// `id` names the collection, album, person, city, memory or notice, or holds the `search_id` of a search; it is
    /// ignored for the other kinds.
    struct Scope {
        kind: ScopeKind,
        id: String,
    }

    /// Other members put assets the user contributed to the shared library in the trash.
    struct Notice {
        id: String,
        /// The names of who did, the latest first.
        trashed_by: Vec<String>,
        /// Seconds since 1970.
        updated_at: i64,
        seen: bool,
        count: u32,
        /// How many were deleted for good since.
        deleted: u32,
        /// Keys of those the library shows in the trash.
        trashed: Vec<i64>,
        /// Keys of the latest few of them.
        previews: Vec<i64>,
    }

    #[repr(u32)]
    enum AlertKind {
        /// A disk of the server fills up.
        Space,
        /// The server does not get to the originals.
        OriginalsAway,
        SnapshotFailed,
        SnapshotOverdue,
        /// Originals are missing or damaged.
        Damage,
        /// A device of the user that backed up regularly has not been heard from for a while.
        SilentDevice,
    }

    /// What waits for space on a disk of the server.
    #[repr(u32)]
    enum Shortage {
        Low,
        DerivedWaits,
        Full,
    }

    /// What a disk of the server holds. One with several of these goes by the first.
    #[repr(u32)]
    enum Disk {
        Originals,
        Database,
        Previews,
    }

    /// Something that needs the user's attention.
    struct Alert {
        id: String,
        /// Seconds since 1970.
        created_at: i64,
        seen: bool,
        kind: AlertKind,
        /// Those of `Space`.
        shortage: Shortage,
        disk: Disk,
        /// How many, for `Damage`.
        damaged: u32,
        /// Those of `SilentDevice`, the time in seconds since 1970.
        device_id: String,
        device: String,
        last_seen_at: i64,
    }

    /// Somebody shares an album with the user.
    struct SharedAlbum {
        id: String,
        album: String,
        name: String,
        owner: String,
        role: AlbumRole,
        /// Seconds since 1970.
        created_at: i64,
        seen: bool,
    }

    /// Files of guests wait for the user, or will soon be deleted because nobody decided about them.
    struct GuestNotice {
        id: String,
        count: u32,
        /// Who sent the last of them, as they call themselves.
        guest: String,
        /// Whether other guests sent some of them too.
        others: bool,
        /// When the first of them is deleted, in seconds since 1970, or 0 when that is not what it is about.
        expires_at: i64,
        updated_at: i64,
        seen: bool,
    }

    /// `trashed` is meaningful only when `settings_known`.
    struct Notices {
        alerts: Vec<Alert>,
        albums: Vec<SharedAlbum>,
        guests: Vec<GuestNotice>,
        entries: Vec<Notice>,
        unseen: u32,
        settings_known: bool,
        trashed: bool,
    }

    #[repr(u32)]
    enum ImageSize {
        Small,
        Regular,
        Large,
        Full,
    }

    #[repr(u32)]
    enum ErrorKind {
        None,
        Offline,
        InvalidAddress,
        Unauthorized,
        SignedOut,
        UnsupportedServer,
        ReadOnly,
        Keyring,
        InvalidCredentials,
        WrongPassword,
        HiddenClosed,
        TooManyAttempts,
        Tls,
        AnotherServer,
        AssetsGone,
        AssetTrashed,
        NotStacked,
        NotContributor,
        Unmovable,
        NotMember,
        SharedLibraryExists,
        AlreadyMember,
        AlreadyInvited,
        UnknownUser,
        InvitationGone,
        PersonGone,
        FacesGone,
        AnotherLibrary,
        UndoGone,
        PictureChanged,
        EditOutdated,
        PlaceTaken,
        TooManyFaces,
        FaceNotDrawn,
        NotAPhoto,
        LaterEdit,
        InvalidEdit,
        SubjectNotKept,
        SubjectGone,
        SubjectsDisabled,
        SubjectsNotReady,
        TooManySubjects,
        ServerMemoryLow,
        SubjectFailed,
        NotAVideo,
        InvalidTrim,
        /// The server could not make what is asked for.
        RenditionUnavailable,
        /// The server does not get to the originals right now.
        OriginalsAway,
        TooManyPresets,
        TooManyPins,
        ImplausibleTime,
        NoCaptureTime,
        Unsupported,
        Cancelled,
        TimedOut,
        SearchUnavailable,
        AlbumGone,
        TripGone,
        AlbumForbidden,
        AlbumEntryForbidden,
        SmartAlbum,
        NotAlbumMember,
        AlbumNotShareable,
        LinkGone,
        LinkExpiryPast,
        FuturePhotosNotAccepted,
        CriteriaGone,
        NotInAlbum,
        DownloadsForbidden,
        ServerFull,
        CopiesTooLarge,
        TooManyCopies,
        CopiesGone,
        TextNotDrawable,
        DiskFull,
        FolderForbidden,
        FolderGone,
        GuestFilesGone,
        GuestFilesNotReady,
        VersionGone,
        VersionExists,
        TooManyVersions,
        InvalidVersionName,
        /// The original is not kept as a version, as it is always there.
        OriginalKept,
        /// The server is too old to keep versions.
        VersionsUnsupported,
        Other,
    }

    /// `account` is meaningful only when `error` is `None`.
    struct SignInResult {
        error: ErrorKind,
        message: String,
        account: Account,
    }

    #[derive(Default)]
    struct PersonRef {
        id: String,
        name: String,
    }

    /// Zero or empty where the server does not know the value; the coordinates are meaningful
    /// only when `has_location`.
    #[derive(Default)]
    struct Details {
        file_name: String,
        mime_type: String,
        width: u32,
        height: u32,
        file_size: u64,
        description: String,
        camera_make: String,
        camera_model: String,
        lens_model: String,
        f_number: f64,
        exposure_time: String,
        iso: u32,
        focal_length: f64,
        city: String,
        state: String,
        country: String,
        /// As in `PlaceSummary`.
        country_code: String,
        has_location: bool,
        latitude: f64,
        longitude: f64,
        /// On Immich; an Elea library knows them by `faces`.
        people: Vec<PersonRef>,
        suggestions: Vec<FaceSuggestion>,
        /// The faces users drew, whose frames can be moved.
        drawn: Vec<String>,
        /// Whether the user corrected the time or the location, and what the file says instead, if anything.
        time_corrected: bool,
        has_original_time: bool,
        original_time: Moment,
        location_corrected: bool,
        has_original_location: bool,
        original_latitude: f64,
        original_longitude: f64,
    }

    /// `details` is meaningful only when `error` is `None`.
    struct DetailsResult {
        error: ErrorKind,
        message: String,
        details: Details,
    }

    /// Where a row of text is from; `Photo` is written in it.
    #[repr(u32)]
    enum FoundIn {
        Caption,
        FileName,
        Photo,
        Camera,
        Keyword,
    }

    struct FoundPart {
        text: String,
        /// Whether it is what was looked for.
        found: bool,
    }

    /// A row of text; its parts one after the other are the row, with its spaces.
    struct FoundRow {
        source: FoundIn,
        parts: Vec<FoundPart>,
    }

    /// By which text an asset was found.
    struct FoundText {
        key: i64,
        rows: Vec<FoundRow>,
    }

    /// Whether a search looked at what the photos show, or why it did not.
    #[repr(u32)]
    enum PictureSearch {
        Searched,
        Disabled,
        NotReady,
        Unavailable,
    }

    struct PhotoSearch {
        text: String,
        /// The key of the collection it stays within; empty for everything.
        collection: String,
        /// At least so many, 0 for any.
        stars: u8,
        /// Without any, which `stars` then does not say.
        unrated: bool,
        keywords: Vec<String>,
        /// At least one of the keywords instead of all.
        any_keyword: bool,
    }

    /// The rest is meaningful only when `error` is `None`.
    struct SearchResult {
        error: ErrorKind,
        message: String,
        texts: Vec<FoundText>,
        pictures: PictureSearch,
    }

    /// A word, from `start` to `end` along its line in parts of that.
    #[derive(PartialEq)]
    struct TextWord {
        text: String,
        start: f64,
        end: f64,
        /// Whether it is what was looked for.
        found: bool,
    }

    /// A line of text in a photo.
    #[derive(PartialEq)]
    struct TextLine {
        /// In parts of the photo, from where the text begins along its upper edge and back along its lower one.
        corners: Vec<Spot>,
        words: Vec<TextWord>,
        /// Whether it stands beside the line before, in the same row.
        goes_on: bool,
    }

    /// A rectangle lying on a photo: its middle and its size in parts of the width of the photo, and by how many degrees
    /// it is turned clockwise.
    struct Strip {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        turn: f64,
    }

    struct SheetLink {
        strip: Strip,
        text: String,
        /// A page over http or https, `mailto:` or `tel:`.
        address: String,
    }

    /// A QR code in a photo.
    #[derive(PartialEq)]
    struct PhotoCode {
        /// As a `TextLine` has them.
        corners: Vec<Spot>,
        text: String,
    }

    struct PlacedCode {
        strip: Strip,
        text: String,
    }

    /// A part of a text, or the number of a character that would not show, such as `U+202E`.
    struct CodePiece {
        text: String,
        hidden: bool,
    }

    /// What the text of a QR code says and where it leads, as `elea_code_text` has it.
    struct CodeReading {
        /// Whether it leads to a page, whose address is the next three one after the other. Nothing else is to be
        /// opened.
        is_address: bool,
        before: String,
        host: String,
        after: String,
        /// Whether the host has letters of other alphabets.
        foreign: bool,
        pieces: Vec<CodePiece>,
    }

    /// `path` is where the file went; meaningful only when `error` is `None`.
    struct ExportResult {
        error: ErrorKind,
        message: String,
        path: String,
    }

    /// As `elea_library::CopyWish`: a `longest_side` of 0 for full size, no `text` for none.
    struct CopyWish {
        longest_side: u32,
        keep_place: bool,
        text: String,
    }

    /// As `elea_library::CopyingProgress`.
    struct CopyingProgress {
        total: u32,
        made: u32,
        fetched: u32,
        part: f64,
    }

    /// As `elea_library::SavedCopies`: `error` says what kept it from going on, and there may be copies all the same.
    struct SavedCopies {
        error: ErrorKind,
        message: String,
        files: Vec<String>,
        missing: u32,
    }

    /// `error` is `None` when the call succeeded.
    struct Outcome {
        error: ErrorKind,
        message: String,
    }

    /// `keys` are the assets that were not in the library already; the rest is meaningful only when `error` is `None`.
    struct MoveResult {
        error: ErrorKind,
        message: String,
        keys: Vec<i64>,
        /// The user can move all of them back.
        reversible: bool,
    }

    /// Changes on their way to the server; `held_up` is `None` while nothing holds them up.
    struct Queue {
        pending: u32,
        held_up: ErrorKind,
        message: String,
    }

    #[repr(u32)]
    enum EventKind {
        Changed,
        RefreshStarted,
        RefreshFinished,
        RefreshFailed,
        AccountChanged,
        QueueChanged,
        ChangeFailed,
        /// Photos that others got an edit without.
        LeftOut,
        /// An edit was saved, but not kept as a version.
        SavedUnnamed,
        NoticesChanged,
        /// The invitations into the shared library or the rules for sharing.
        SharingChanged,
        PresetsChanged,
        /// The area of what the user hides was opened, closed or read again.
        HiddenChanged,
        /// What guests sent, or how much of it there is.
        GuestsChanged,
        /// How reading an album went that `open_album` opened.
        AlbumRead,
    }

    unsafe extern "C++" {
        include!("bridge/events.h");

        type EventSink;
        /// `count` is meaningful only for `LeftOut`, `album` only for `AlbumRead`.
        fn deliver(self: &EventSink, kind: EventKind, error: ErrorKind, message: &str, count: u32, album: &str);

        include!("bridge/browser.h");

        type BrowserOpener;
        fn open(self: &BrowserOpener, url: &str);
    }

    extern "Rust" {
        type Library;
        /// One photo being edited, with every step since it was opened.
        type Editor;
        /// The light and colour an editor has at a moment.
        type Light;
        /// The same with what only a later version knows of them.
        type Colour;
        /// What an editor leaves of a photo at a moment, with the vignette and the grain over it.
        type Finish;
        /// The pattern of grain for one size of a picture, in any strength.
        type Grain;
        /// The picture a photo is edited on, without its edit.
        type Darkroom;
        /// As `elea_library::ExportControl`.
        type ExportControl;
        fn new_export_control() -> Box<ExportControl>;
        fn stop(self: &ExportControl);
        fn stop_waiting(self: &ExportControl);
        fn waits(self: &ExportControl) -> bool;
        /// As `elea_library::CopyControl`.
        type CopyControl;
        fn new_copy_control() -> Box<CopyControl>;
        fn stop(self: &CopyControl);
        fn progress(self: &CopyControl) -> CopyingProgress;
        /// Copies the server took the order for, or why it did not.
        type CopyOrder;
        /// The versions to copy a photo in, in the order they were added; without any it is copied as it shows.
        type CopiedVersions;
        fn new_copied_versions() -> Box<CopiedVersions>;
        fn add(self: &mut CopiedVersions, state: &PhotoState);
        fn error(self: &CopyOrder) -> ErrorKind;
        /// What to call a single copy; empty for several.
        fn file_name(self: &CopyOrder) -> String;
        /// Light and colour, ready for any photo to be drawn with.
        type Development;
        /// A part of a photo in full size with its retouching, to be looked at closely.
        type Excerpt;
        /// A stroke of a brush while it is drawn.
        type Stroke;
        /// Where a mask is, as it is to be shown.
        type MaskArea;
        /// Which spot is chosen, what of it is held and how the next one will be.
        type SpotTool;
        /// What there is to be found for a spot, which takes too long for the thread of the interface.
        type SpotSearch;
        type SpotAnswer;
        /// Which of the eyes that are red no more is chosen and what of it is held.
        type EyeTool;
        /// Where a pupil is to be found, which takes too long for the thread of the interface.
        type EyeTask;
        type EyeAnswer;
        /// What styles are laid on: the light and colour of a photo without one, and what is shown of it.
        type Ground;
        /// A photo as styles are fitted to it.
        type Sitting;
        type Styling;
        /// A style as it would be laid on a photo.
        type Fitting;
        /// Every edit a photo ever had.
        type History;
        /// The states of a photo since it was opened in an editor.
        type Steps;
        /// A state a photo was in.
        type Stage;
        /// What a photo shows, and the states of it that are kept under names.
        type PhotoStates;
        type PhotoState;
        /// The text of a photo as it lies on it, and what of it is selected. Points and strips are in parts of the width
        /// of the photo, both ways.
        type TextSheet;

        fn new_text_sheet(lines: Vec<TextLine>) -> Box<TextSheet>;
        /// Where codes lie on a photo that is `aspect` times as wide as it is high, in parts of its width both ways.
        fn place_codes(codes: &Vec<PhotoCode>, aspect: f64) -> Vec<PlacedCode>;
        fn read_code(text: &str) -> CodeReading;
        fn is_empty(self: &TextSheet) -> bool;
        /// Every word, to be measured.
        fn words(self: &TextSheet) -> Vec<String>;
        /// How far each UTF-16 unit of the word at that place in `words` reaches, in any measure.
        fn measure(self: &mut TextSheet, word: usize, reaches: &[f64]);
        /// For a photo that is `aspect` times as wide as it is high.
        fn lay_on(self: &mut TextSheet, aspect: f64);
        fn lines(self: &TextSheet) -> Vec<Strip>;
        fn found(self: &TextSheet) -> Vec<Strip>;
        fn links(self: &TextSheet) -> Vec<SheetLink>;
        fn is_on_word(self: &TextSheet, x: f64, y: f64, slack: f64) -> bool;
        /// Where the link at that point leads; empty for none.
        fn link_at(self: &TextSheet, x: f64, y: f64, slack: f64) -> String;
        /// Selects from the letter nearest to a point on, up to the one `extend` names.
        fn begin(self: &mut TextSheet, x: f64, y: f64);
        fn extend(self: &mut TextSheet, x: f64, y: f64);
        fn select_word(self: &mut TextSheet, x: f64, y: f64);
        fn select_row(self: &mut TextSheet, x: f64, y: f64);
        fn select_all(self: &mut TextSheet);
        fn clear(self: &mut TextSheet);
        /// What is selected of each line.
        fn selected(self: &TextSheet) -> Vec<Strip>;
        fn selected_text(self: &TextSheet) -> String;
        fn whole_text(self: &TextSheet) -> String;

        fn open_library(data: &str, cache: &str, sink: UniquePtr<EventSink>) -> Result<Box<Library>>;
        fn account(self: &Library) -> Account;
        fn sign_in(self: &Library, server: &str, api_key: &str, read_only: bool) -> SignInResult;
        /// Blocks on the network.
        fn sign_in_elea(
            self: &Library,
            server: &str,
            username: &str,
            password: &str,
            device_name: &str,
        ) -> SignInResult;
        /// Blocks until the browser answers, `cancel_browser_sign_in` is called, or ten minutes pass. `done` and
        /// `refused` are the sentences of the pages the browser lands on.
        fn sign_in_elea_with_browser(
            self: &Library,
            server: &str,
            device_name: &str,
            done: &str,
            refused: &str,
            opener: &BrowserOpener,
        ) -> SignInResult;
        fn cancel_browser_sign_in(self: &Library);
        /// Blocks on the network: on an Elea server the install's device is signed out first.
        fn sign_out(self: &Library) -> Outcome;
        fn refresh(self: &Library);
        fn refresh_members(self: &Library, scope: &Scope);
        fn timeline(self: &Library, scope: &Scope) -> Result<Vec<AssetRow>>;
        /// These assets in the same order, wherever they are shown; without those that are gone, in the trash or hidden.
        fn assets(self: &Library, keys: &[i64]) -> Result<Vec<AssetRow>>;
        /// How large a photo is in full size.
        fn photo_size(self: &Library, key: i64) -> Result<PhotoSize>;
        /// A photo and those of the same subject the server finds around it, in the order they were taken. Blocks on
        /// the network.
        fn nearby(self: &Library, key: i64) -> NearbyPhotos;
        /// The stack an asset is in.
        fn stack(self: &Library, scope: &Scope, key: i64) -> Result<Stack>;
        /// The assets with what else the scope shows of their stacks.
        fn with_stacks(self: &Library, scope: &Scope, keys: &[i64]) -> Result<Vec<i64>>;
        fn library_filter(self: &Library) -> LibraryFilter;
        fn set_library_filter(self: &Library, filter: LibraryFilter);
        fn has_shared_library(self: &Library) -> Result<bool>;
        fn origin(self: &Library, key: i64) -> Result<Origin>;
        fn whereabouts(self: &Library, keys: &[i64]) -> Result<Whereabouts>;
        /// The codecs the app's player decodes, comma-separated: `h264`, `hevc`, `vp9`, `av1`, `aac`, `mp3`, `opus`.
        fn set_video_codecs(self: &Library, codecs: &str);
        fn albums(self: &Library) -> Result<Vec<AlbumSummary>>;
        /// Keeps what is in an album up to date until `close_album`.
        fn open_album(self: &Library, id: &str);
        fn close_album(self: &Library, id: &str);
        fn album_entry(self: &Library, album: &str, key: i64) -> Result<AlbumEntry>;
        fn album_order(self: &Library, id: &str) -> Result<AlbumOrder>;
        fn set_album_order(self: &Library, id: &str, order: AlbumOrder) -> Outcome;
        /// Takes a moment in a large library.
        fn collections(self: &Library) -> Result<Collections>;
        /// In the order the user gave them, also those the library shows nothing of.
        fn pins(self: &Library) -> Result<Pins>;
        /// The trips the library filter shows something of, hidden ones too, the latest first. Takes a moment in a large
        /// library.
        fn trips(self: &Library, german: bool) -> Result<Vec<Trip>>;
        /// Names a trip; an empty name takes the one it has away.
        fn rename_trip(self: &Library, trip: &str, name: &str) -> Outcome;
        fn hide_trip(self: &Library, trip: &str, hidden: bool) -> Outcome;
        fn people(self: &Library) -> Result<Vec<PersonSummary>>;
        /// Those of every library, whichever the timelines show.
        fn all_people(self: &Library) -> Result<Vec<PersonSummary>>;
        /// The faces of a person outside the trash, the largest first.
        fn faces_of(self: &Library, person: &str) -> Result<Vec<String>>;
        /// Blocks on the network.
        fn people_status(self: &Library) -> PeopleStatus;
        /// Without what the user answered already. Blocks on the network.
        fn people_suggestions(self: &Library) -> PeopleSuggestions;
        // Decisions about people are queued as the changes below.
        /// An empty name takes it away.
        fn rename_person(self: &Library, person: &str, name: &str) -> PeopleEdit;
        fn hide_person(self: &Library, person: &str, hidden: bool) -> PeopleEdit;
        fn set_person_cover(self: &Library, person: &str, face: &str) -> Outcome;
        /// Only for an action the user confirmed.
        fn merge_people(self: &Library, person: &str, other: &str) -> PeopleEdit;
        fn create_person(self: &Library, faces: &FaceChoice, name: &str) -> PeopleEdit;
        fn assign_faces(self: &Library, person: &str, faces: &FaceChoice) -> PeopleEdit;
        fn reject_faces(self: &Library, person: &str, faces: &FaceChoice) -> PeopleEdit;
        fn keep_people_apart(self: &Library, person: &str, other: &str) -> PeopleEdit;
        /// Marks a face nobody found, of the person or, when `person` is empty, of somebody new with this name.
        fn add_face(
            self: &Library,
            key: i64,
            place: &FacePlace,
            geometry: &str,
            person: &str,
            name: &str,
        ) -> PeopleEdit;
        /// Moves a frame a user drew.
        fn move_face(self: &Library, face: &str, place: &FacePlace, geometry: &str) -> PeopleEdit;
        /// Says that a face is none.
        fn dismiss_face(self: &Library, face: &str) -> PeopleEdit;
        fn undo_people_edit(self: &Library, undo: &str) -> Outcome;
        // Edits of photos are queued as the changes below.
        /// Clockwise by 1 to 3 quarters. Videos are left out, and refused alone.
        fn turn(self: &Library, keys: &[i64], quarters: u8) -> PhotosEdited;
        /// Shows photos as their files are, with their own light and colour.
        fn reset_edits(self: &Library, keys: &[i64]) -> PhotosEdited;
        /// Keeps the light and colour of a photo for others, until the user signs out. Whether there is any.
        fn copy_colour_of(self: &Library, key: i64) -> Result<bool>;
        fn has_copied_colour(self: &Library) -> bool;
        /// Gives photos the light and colour copied last in place of their own. Videos are left out, and refused alone.
        fn paste_colour_into(self: &Library, keys: &[i64]) -> PhotosEdited;
        fn undo_edits(self: &Library, undo: &str) -> Outcome;
        fn edit_summary(self: &Library, key: i64) -> Result<EditSummary>;
        // So are the parts that videos show.
        /// Shows only this part of a video, in milliseconds of the whole.
        fn trim(self: &Library, key: i64, start_ms: u64, end_ms: u64) -> PhotosEdited;
        fn untrim(self: &Library, key: i64) -> PhotosEdited;
        fn undo_trim(self: &Library, undo: &str) -> Outcome;
        fn trimming(self: &Library, key: i64) -> Result<Trimming>;
        /// Blocks on the network.
        fn trim_history(self: &Library, key: i64) -> TrimHistory;
        fn video_extent(self: &Library, key: i64) -> Result<VideoExtent>;
        fn contents(self: &Library, key: i64) -> Result<PhotoContents>;
        // What is said of photos is queued as the changes below.
        /// Says of those of the photos that show `content` that they do not.
        fn deny_content(self: &Library, keys: &[i64], content: PhotoContent) -> PhotosEdited;
        /// Says that a photo shows just `shows`.
        fn recognise(self: &Library, key: i64, shows: &[PhotoContent]) -> PhotosEdited;
        fn undo_contents(self: &Library, undo: &str) -> Outcome;
        fn labels(self: &Library, key: i64) -> Result<PhotoLabels>;
        /// Whether the server has stars and keywords, as far as it has told.
        fn tells_labels(self: &Library) -> Result<bool>;
        /// Those in use, the usual ones first.
        fn keywords(self: &Library) -> Result<Vec<String>>;
        fn keyword(text: &str) -> Keyword;
        /// 0 stars take them away.
        fn rate(self: &Library, key: i64, stars: u8) -> Outcome;
        fn label(self: &Library, key: i64, keyword: &str, belongs: bool) -> Outcome;
        fn label_shares(self: &Library, keys: &[i64]) -> Result<LabelShares>;
        fn relabel(self: &Library, keys: &[i64], change: &LabelChange) -> PhotosEdited;
        /// Gives each photo back the stars and keywords it had, unless somebody changed them since.
        fn undo_labels(self: &Library, undo: &str) -> LabelsRestored;
        /// Blocks on the network.
        fn collection_progress(self: &Library) -> CollectionProgress;
        /// Blocks on the network.
        fn open_editor(self: &Library, key: i64) -> OpenedEditor;
        fn save_edit(self: &Library, key: i64, editor: &Editor) -> PhotosEdited;
        /// The same, and keeps the photo as a version, too; `earlier` is for what it showed before, empty for none.
        fn save_version(self: &Library, key: i64, editor: &Editor, name: &str, earlier: &str) -> PhotosEdited;
        fn photo_states(self: &Library, key: i64) -> Result<Box<PhotoStates>>;
        /// Of what the server sends as JSON.
        fn photo_states_of(edit: &str, versions: &str) -> Box<PhotoStates>;
        /// The file as it is.
        fn original_state() -> Box<PhotoState>;
        /// In the order of the server.
        fn versions(self: &PhotoStates) -> Vec<KeptVersion>;
        fn version(self: &PhotoStates, index: u32) -> Box<PhotoState>;
        fn shown(self: &PhotoStates) -> Box<PhotoState>;
        /// What a state is kept as; empty for nothing.
        fn name_of(self: &PhotoStates, state: &PhotoState) -> String;
        fn is_same(self: &PhotoState, other: &PhotoState) -> bool;
        fn is_original(self: &PhotoState) -> bool;
        /// Whether this version knows all of it. Otherwise it can neither be drawn nor chosen here.
        fn is_known(self: &PhotoState) -> bool;
        fn style(self: &PhotoState) -> StyleName;
        /// Shows a photo in a state it was in, for everyone who sees it.
        fn show_state(self: &Library, key: i64, state: &PhotoState) -> PhotosEdited;
        /// Keeps a state under a name, which goes from any other state.
        fn keep_version(self: &Library, key: i64, name: &str, state: &PhotoState) -> Outcome;
        fn rename_version(self: &Library, key: i64, from: &str, to: &str) -> Outcome;
        /// Its state stays in the history.
        fn drop_version(self: &Library, key: i64, name: &str) -> VersionDropped;
        fn restore_version(self: &Library, undo: &str) -> Outcome;
        /// The photo in a state it was in. Blocks.
        fn picture_in(self: &Library, key: i64, state: &PhotoState, size: ImageSize) -> Result<Image>;
        /// What saving would make of a photo in these states.
        fn state_to_save(self: &Editor, states: &PhotoStates) -> Box<PhotoState>;
        /// Of a photo of this size that nobody edited yet.
        fn new_editor(width: u32, height: u32) -> Box<Editor>;
        fn state(self: &Editor) -> EditorState;
        fn turn(self: &mut Editor, quarters: u8);
        fn mirror(self: &mut Editor);
        /// By degrees, as far as the photo is large enough for.
        fn straighten(self: &mut Editor, degrees: f64);
        /// Straightens and, if it `tilts`, tilts the photo as the lines in it tell, whose picture is in `room`.
        fn level(self: &mut Editor, room: &Darkroom, tilts: bool) -> Levelling;
        /// Whether the photo is large enough to be cut to a ratio.
        fn takes_ratio(self: &Editor, ratio: CropRatio) -> bool;
        fn set_ratio(self: &mut Editor, ratio: CropRatio);
        fn set_upright(self: &mut Editor, upright: bool);
        /// Takes hold of the crop as it is, for `drag`.
        fn grab(self: &mut Editor);
        /// Drags the side or corner of the crop at `side_x` and `side_y`, -1 for its left or top, 1 for its right or
        /// bottom and 0 for neither, or all of it, by pixels of the photo since `grab`.
        fn drag(self: &mut Editor, side_x: i8, side_y: i8, x: f64, y: f64);
        /// The end of a drag or of a key press.
        fn settle(self: &mut Editor);
        /// Shows the photo as its file is.
        fn reset(self: &mut Editor);
        fn limits(setting: LightSetting) -> Limits;
        fn amount(self: &Editor, setting: LightSetting, index: u8) -> f64;
        /// As far towards `value` as the setting goes.
        fn set_amount(self: &mut Editor, setting: LightSetting, index: u8, value: f64);
        /// Sets the temperature and the tint so that what lies at a point of the frame becomes grey, whose picture is in
        /// `room`.
        fn pick_white(self: &mut Editor, room: &Darkroom, x: f64, y: f64) -> Pick;
        /// Takes hold of a part of the colour ranges, one of the three settings of them, that change what lies at a point
        /// of the frame, whose picture is in `room`.
        fn aim(self: &mut Editor, room: &Darkroom, x: f64, y: f64, part: LightSetting) -> AimedRanges;
        /// Changes what is held by so much from what it was.
        fn move_aimed(self: &mut Editor, by: f64);
        fn has_section(self: &Editor, section: LightSection) -> bool;
        fn reset_section(self: &mut Editor, section: LightSection);
        /// The points of a curve, both 0 to 255, at least those at its ends.
        fn curve(self: &Editor, channel: CurveChannel) -> Vec<Spot>;
        /// A curve in points close enough to be joined by straight lines.
        fn curve_line(self: &Editor, channel: CurveChannel) -> Vec<Spot>;
        /// As far as its neighbours leave room.
        fn move_point(self: &mut Editor, channel: CurveChannel, index: u8, x: f64, y: f64);
        /// The index of the new point; -1 when there is no room for it.
        fn add_point(self: &mut Editor, channel: CurveChannel, x: f64, y: f64) -> i32;
        /// Adds a point on the curve in the middle of the widest gap; its index, -1 when there is no room.
        fn split_curve(self: &mut Editor, channel: CurveChannel) -> i32;
        /// Those at the ends stay.
        fn remove_point(self: &mut Editor, channel: CurveChannel, index: u8);
        /// As `copy_colour_of`, of what the editor shows.
        fn copy_colour(self: &Library, editor: &Editor) -> bool;
        /// Whether something was copied.
        fn paste_colour(self: &Library, editor: &mut Editor) -> bool;
        fn light(self: &Editor) -> Box<Light>;
        fn colour(self: &Editor) -> Box<Colour>;
        /// Whether this version knows all they do.
        fn is_all_known(self: &Colour) -> bool;
        /// Once the light behind the photo is there. Takes a step where that changes what was done. Nothing may be held.
        fn start_from_light(self: &mut Editor);
        /// Once there is none any more.
        fn leave_light(self: &mut Editor);
        fn masks(self: &Editor) -> Vec<MaskSummary>;
        /// How many a photo can have.
        fn most_masks() -> usize;
        /// From now on masks may be of this subject or sky, or of this person as the one who was chosen last.
        fn use_subject(self: &mut Editor, found: &FoundSubject);
        /// Whether they may be of one of this kind, which is known by the masks there are or since then.
        fn has_subject(self: &Editor, kind: SubjectKind) -> bool;
        /// What of a photo an improvement can be of, if that is known.
        type Improvable;
        fn is_any(self: &Improvable) -> bool;
        fn is_same(self: &Improvable, other: &Improvable) -> bool;
        fn is_of_persons(self: &Improvable) -> bool;
        fn is_everyone(self: &Improvable) -> bool;
        fn no_improvable() -> Box<Improvable>;
        /// Everyone together is at 0 where they were found, and the persons follow in their order.
        fn improvable(self: &FoundPersons, place: u32) -> Box<Improvable>;
        /// Whom the next one is for: who has one, or else who was `held` last. `persons` count once they are known.
        fn for_whom(self: &Editor, persons: &FoundPersons, is_known: bool, held: &Improvable) -> ForWhom;
        /// What masks may be of, as `has_subject` has it.
        fn improvable(self: &Editor, kind: SubjectKind) -> Box<Improvable>;
        /// In the order in which they are offered.
        fn improvements_of(improved: Improved) -> Vec<Improvement>;
        /// How they begin in the photo without its edit. Empty when next to nothing of the subject is there, or the room does
        /// not know where.
        fn starts_on(self: &Darkroom, subject: &Improvable) -> Vec<ImprovementStart>;
        fn improvement(self: &Editor, improved: Improved) -> LaidImprovement;
        /// Puts one in the place of that which the photo has, or with a `strength` of 0 none. What follows one that is `held`
        /// by a slider belongs to the same step. What there is no room for changes nothing.
        fn improve(
            self: &mut Editor,
            subject: &Improvable,
            improvement: Improvement,
            strength: u32,
            held: bool,
        ) -> MaskFull;
        /// What that would make of the photo.
        fn improved(self: &Editor, subject: &Improvable, improvement: Improvement, strength: u32) -> ImprovedStage;
        /// Adds a mask that changes nothing yet, a gradient or a circle to the middle of what the crop leaves; its place, -1
        /// when there is no room for one or it is to be of a subject and none is known.
        fn add_mask(self: &mut Editor, kind: MaskKind) -> i32;
        /// The place of the copy, as `add_mask`.
        fn duplicate_mask(self: &mut Editor, index: u32) -> i32;
        fn remove_mask(self: &mut Editor, index: u32);
        fn invert_mask(self: &mut Editor, index: u32);
        /// Those of the mask at a place, with the one that a stroke may begin there and that joins the others as said.
        fn shapes(self: &Editor, place: ShapePlace, joining: MaskJoining) -> Vec<ShapeSummary>;
        /// What is in the way of more; `index` is that of the mask it is about.
        fn mask_room(self: &Editor, index: u32) -> MaskRoom;
        /// How many shapes a mask can have, and all masks of a photo together.
        fn most_mask_shapes() -> usize;
        fn most_shapes() -> usize;
        /// Adds a shape to a mask as `add_mask` does to the photo; its place among the shapes, -1 in the same cases.
        fn add_shape(self: &mut Editor, index: u32, kind: MaskKind, joining: MaskJoining) -> i32;
        /// Not for the first one.
        fn join_shape(self: &mut Editor, place: ShapePlace, joining: MaskJoining);
        fn invert_shape(self: &mut Editor, place: ShapePlace);
        /// With the first one all of the mask goes.
        fn remove_shape(self: &mut Editor, place: ShapePlace);
        /// How softly its circle ends, from 0 to 100; 0 without one.
        fn feather(self: &Editor, place: ShapePlace) -> f64;
        fn set_feather(self: &mut Editor, place: ShapePlace, value: f64);
        /// 0 for what no mask changes.
        fn mask_amount(self: &Editor, index: u32, setting: LightSetting) -> f64;
        fn set_mask_amount(self: &mut Editor, index: u32, setting: LightSetting, value: f64);
        fn set_mask_range(self: &mut Editor, index: u32, low: f64, high: f64);
        /// Leaves the mask only where the photo has the colour of what lies at a point of the frame, whose picture is in
        /// `room`.
        fn pick_mask_colour(self: &mut Editor, room: &Darkroom, index: u32, x: f64, y: f64) -> Pick;
        /// How different other colours may be from one that was just picked.
        fn new_tolerance() -> f64;
        fn set_mask_tolerance(self: &mut Editor, index: u32, tolerance: f64);
        fn clear_mask_colour(self: &mut Editor, index: u32);
        /// Leaves the mask everywhere but in its range of brightness, or only there again.
        fn invert_mask_range(self: &mut Editor, index: u32);
        /// The same for its range of colours.
        fn invert_mask_colour(self: &mut Editor, index: u32);
        /// The lines of a gradient are `reach` pixels of the photo long to either side.
        fn mask_outline(self: &Editor, place: ShapePlace, reach: f64) -> MaskOutline;
        /// The point on the edge of its circle on the way from the middle to a point of the frame.
        fn mask_edge(self: &Editor, place: ShapePlace, x: f64, y: f64) -> Spot;
        /// Brings what is held of a shape to a point of the frame.
        fn drag_mask(self: &mut Editor, place: ShapePlace, grip: MaskGrip, x: f64, y: f64);
        /// Turns its circle clockwise by degrees.
        fn turn_mask(self: &mut Editor, place: ShapePlace, degrees: f64);
        /// Whether a further stroke fits, also one that begins the mask after the last one or the next shape of a mask.
        fn takes_stroke(self: &Editor, place: ShapePlace) -> bool;
        /// Begins one of the shape with this place at a point of the frame, each pixel of which is `scaling` of the screen.
        /// `joining` is of a shape that begins with it.
        fn begin_stroke(
            self: &Editor,
            place: ShapePlace,
            joining: MaskJoining,
            brush: &Brush,
            x: f64,
            y: f64,
            scaling: f64,
        ) -> Box<Stroke>;
        /// Keeps a stroke, in a new mask or shape where it begins that; the place of the mask, -1 when it does not fit.
        fn add_stroke(self: &mut Editor, stroke: &Stroke) -> i32;
        /// Goes on to a point of the frame.
        fn go_to(self: &mut Stroke, x: f64, y: f64);
        /// How wide a brush paints at a point of the frame, in pixels of the screen, of which each of the photo has
        /// `scaling`.
        fn brush_radius(editor: &Editor, brush: &Brush, x: f64, y: f64, scaling: f64) -> f64;
        /// The same for a stroke, whose size in the photo stays.
        fn radius_at(self: &Stroke, x: f64, y: f64, scaling: f64) -> f64;
        fn area(self: &Editor, index: u32) -> Box<MaskArea>;
        /// With a stroke of it that is being drawn.
        fn painted_area(self: &Editor, stroke: &Stroke) -> Box<MaskArea>;
        fn is_same(self: &MaskArea, other: &MaskArea) -> bool;
        /// `color`, whose channels are red, green, blue and the alpha, as opaque as there is of the mask, with the alpha in
        /// the colour. The first call may take a while.
        fn area(self: &Darkroom, area: &MaskArea, color: [u8; 4]) -> Image;
        fn new_spot_tool() -> Box<SpotTool>;
        /// How many spots a photo can have.
        fn most_spots() -> usize;
        /// For another photo.
        fn forget(self: &mut SpotTool);
        /// Whatever was held may be gone.
        fn let_go(self: &mut SpotTool);
        /// The place of the chosen spot; -1 without any.
        fn chosen(self: &SpotTool, editor: &Editor) -> i32;
        fn notice(self: &SpotTool) -> SpotNotice;
        /// Whether something is being looked for that is to be part of the edit.
        fn is_searching(self: &SpotTool) -> bool;
        /// Whether the size is being changed, under whose outline alone the photo is to be seen.
        fn is_sizing(self: &SpotTool) -> bool;
        /// 1 to 100, of the chosen spot or else the next one, as `copies`.
        fn size(self: &SpotTool, editor: &Editor) -> f64;
        /// Whether it shows something else as that is, not fitted to what is around the spot.
        fn copies(self: &SpotTool, editor: &Editor) -> bool;
        /// Whether spots are marked.
        fn shows(self: &SpotTool) -> bool;
        fn set_shows(self: &mut SpotTool, shows: bool);
        /// Has none chosen, as something else is done to the photo.
        fn leave(self: &mut SpotTool);
        fn choose(self: &mut SpotTool, editor: &Editor, index: u32);
        /// Of the chosen spot not before `settle_size`.
        fn resize(self: &mut SpotTool, size: f64);
        fn settle_size(self: &mut SpotTool, editor: &Editor);
        fn set_copies(self: &mut SpotTool, editor: &mut Editor, copies: bool);
        /// Removes the chosen spot; `goes_on` has the one after it chosen.
        fn remove(self: &mut SpotTool, editor: &mut Editor, goes_on: bool);
        /// Moves what the chosen spot shows by keys, so many steps in the frame.
        fn nudge(self: &mut SpotTool, editor: &mut Editor, right: i32, down: i32, is_far: bool);
        /// Takes back what was set last while something is being looked for it. Whether there was something.
        fn drop_last(self: &mut SpotTool) -> bool;
        /// With marks within `near` pixels of the frame.
        fn under(self: &SpotTool, editor: &Editor, x: f64, y: f64, near: f64) -> Under;
        /// Takes hold of what is there, or begins a spot. Each pixel of the frame is `scaling` of the screen.
        fn press(self: &mut SpotTool, editor: &Editor, x: f64, y: f64, near: f64, scaling: f64) -> bool;
        fn go_to(self: &mut SpotTool, editor: &mut Editor, x: f64, y: f64);
        fn release(self: &mut SpotTool, editor: &mut Editor);
        /// The pointer was taken away.
        fn cancel(self: &mut SpotTool, editor: &mut Editor);
        fn marks(self: &SpotTool, editor: &Editor) -> SpotMarks;
        /// Of the chosen or the next spot at a point of the frame, in pixels of that.
        fn radius_at(self: &SpotTool, editor: &Editor, x: f64, y: f64) -> f64;
        /// What is next to be found.
        fn search(self: &SpotTool, editor: &Editor) -> Box<SpotSearch>;
        /// Goes on with what was found, unless nobody waits for it any more.
        fn take(self: &mut SpotTool, editor: &mut Editor, answer: &SpotAnswer);
        /// Whether there is anything.
        fn is_due(self: &SpotSearch) -> bool;
        /// Looks for it in the photo of `room`.
        fn run(self: &SpotSearch, room: &Darkroom) -> Box<SpotAnswer>;
        fn new_eye_tool() -> Box<EyeTool>;
        /// How many eyes a photo can have.
        fn most_eyes() -> usize;
        /// For another photo.
        fn forget(self: &mut EyeTool);
        /// Whatever was held may be gone.
        fn let_go(self: &mut EyeTool);
        /// The place of the chosen eye; -1 without any.
        fn chosen(self: &EyeTool, editor: &Editor) -> i32;
        fn notice(self: &EyeTool) -> EyeNotice;
        /// Whether something is being looked for that is to be part of the edit.
        fn is_searching(self: &EyeTool) -> bool;
        /// Whether that takes all pixels of the photo.
        fn needs_file(self: &EyeTool) -> bool;
        /// Whether eyes are marked.
        fn shows(self: &EyeTool) -> bool;
        fn set_shows(self: &mut EyeTool, shows: bool);
        fn choose(self: &mut EyeTool, index: u32);
        /// Leaves the chosen eye as red as it was; `goes_on` has the one after it chosen.
        fn remove(self: &mut EyeTool, editor: &mut Editor, goes_on: bool);
        /// Takes back what was clicked last while it is being looked for. Whether there was something.
        fn drop_last(self: &mut EyeTool) -> bool;
        /// Each pixel of the frame is `scaling` of the screen, as below.
        fn under(self: &EyeTool, editor: &Editor, x: f64, y: f64, scaling: f64) -> Under;
        /// Takes hold of what is there, or begins a click. Whether there is anything.
        fn press(self: &mut EyeTool, editor: &Editor, x: f64, y: f64, scaling: f64) -> bool;
        fn go_to(self: &mut EyeTool, x: f64, y: f64);
        fn release(self: &mut EyeTool, editor: &Editor);
        /// The pointer was taken away.
        fn cancel(self: &mut EyeTool);
        fn marks(self: &EyeTool, editor: &Editor, scaling: f64) -> EyeMarks;
        /// What is next to be done.
        fn task(self: &EyeTool) -> Box<EyeTask>;
        /// Goes on with what was found, unless nobody waits for it any more.
        fn take(self: &mut EyeTool, editor: &mut Editor, answer: &EyeAnswer);
        /// Goes on with what the preview had, as the file is not to be had.
        fn go_without_file(self: &mut EyeTool, editor: &mut Editor);
        /// Whether there is anything.
        fn is_due(self: &EyeTask) -> bool;
        /// Whether it is to be done with all pixels of the photo.
        fn needs_file(self: &EyeTask) -> bool;
        /// Looks at the preview, the photo of `room`.
        fn run(self: &EyeTask, room: &Darkroom) -> Box<EyeAnswer>;
        /// Looks at all `pixels` of the photo, RGBA and in the space of its preview.
        fn run_in_file(self: &EyeTask, pixels: &[u8], width: u32, height: u32) -> Box<EyeAnswer>;
        /// The vignette to lay over what the crop leaves, in this size: RGBA with the alpha in the colour, without any
        /// pixels when there is none.
        fn veil(self: &Editor, width: u32, height: u32) -> Image;
        fn finish(self: &Editor) -> Box<Finish>;
        /// For a picture of this size, which takes a while.
        fn grain(self: &Finish, width: u32, height: u32) -> Box<Grain>;
        /// The strongest grain for `grain.frag`, RGBA: how far it moves a pixel in 256th parts of a step of 255 above
        /// 32768, in red the high byte of that and in green the low one. Empty without grain.
        fn texels(self: &Grain) -> &[u8];
        /// All that is seen of a photo, as large as `grain` was found for. `pixels` are RGBA and show the whole photo in
        /// light and colour.
        fn draw(self: &Finish, pixels: &[u8], width: u32, height: u32, grain: &Grain) -> Image;
        /// Where in what this shows of a photo noise and sharpness are seen best, in parts of the sides of the photo. The
        /// first call takes a while.
        fn busiest(self: &Finish, room: &Darkroom) -> Spot;
        /// The same for the photo as it would be without its retouching.
        fn without_retouching(self: &Light) -> Box<Light>;
        /// Whether a photo is developed the same with either: grain is laid over it later.
        fn develops_as(self: &Light, other: &Light) -> bool;
        /// The same but for sharpness and noise reduction.
        fn colours_as(self: &Light, other: &Light) -> bool;
        /// Whether it changes nothing, apart from its masks and retouching.
        fn is_neutral(self: &Light) -> bool;
        /// Coarsely unless `fine`, which takes several times as long, or known already. `room` is that of the photo.
        /// Blocks on the network for an imported look.
        fn develop(self: &Library, room: &Darkroom, light: &Light, fine: bool) -> Box<Development>;
        /// Whether the look of the light and colour is in it; otherwise all else is.
        fn is_complete(self: &Development) -> bool;
        /// How far light is evened out, 0 to 1.
        fn even_light(self: &Development) -> f32;
        /// Texture, clarity and dehazing, -1 to 1.
        fn detail(self: &Development) -> [f32; 3];
        /// In stops.
        fn exposure(self: &Development) -> f32;
        /// Whether the photo or a mask of it changes its detail.
        fn needs_detail(self: &Development) -> bool;
        /// How many samples a table has along each side.
        fn table_size(self: &Development) -> u32;
        /// The table of the photo and then those of its masks that change something: each its shaper and then its
        /// samples, red changing first and blue last.
        fn tables(self: &Development) -> Texels;
        /// Whether these are the tables of another development.
        fn has_tables_of(self: &Development, other: &Development) -> bool;
        /// Whether it starts from the light behind the photo, whose `codes` it then takes.
        fn is_lit(self: &Development) -> bool;
        /// What the light of the photo is multiplied with by the code behind it, one below the other as `tables` has them:
        /// only what differs from 1.
        fn relights(self: &Development) -> Texels;
        /// How many samples each of those has along each side; 0 without any.
        fn relight_size(self: &Development) -> u32;
        /// Which of those is that of the photo and which the one of each mask of `tables`, from 1 on, or 0 for none.
        fn relight_places(self: &Development) -> Vec<f32>;
        /// What each of these masks adds to texture, clarity, dehazing and exposure.
        fn mask_amounts(self: &Development) -> Vec<f32>;
        /// The brightness each of them begins and ends at, 0 to 1.
        fn mask_ranges(self: &Development) -> Vec<f32>;
        /// For each of them 1 where its range of brightness leaves everything but what is within its ends, else 0, and then the
        /// same for its range of colours.
        fn mask_inversions(self: &Development) -> Vec<f32>;
        /// Whether one of them has such ends.
        fn needs_brightness(self: &Development) -> bool;
        /// For each of them two rows of three numbers, which take the tint of the photo and 1 to where the colours it is left in
        /// are within 1 of the middle; it fades up to 2. All of them are 0 without such a range.
        fn mask_tints(self: &Development) -> Vec<f32>;
        fn needs_tints(self: &Development) -> bool;
        /// Whether these masks lie where those of another development of the photo do.
        fn covers_as(self: &Development, other: &Development) -> bool;
        /// How much of them is where: four in the channels of a picture, and the next four below it. With a subject in one
        /// of them that is where nothing is of its subject, and below all of that follows the same where everything is.
        fn coverage(self: &Development) -> Image;
        /// How many maps of the subject and of the sky they are of, two at most.
        fn subject_count(self: &Development) -> u32;
        /// What tells how far a pixel is of them, one map below the other: the roots of its light times the first three
        /// numbers plus the fourth, before that is made steeper. The same for as long as `covers_as`.
        fn subject_maps(self: &Development) -> Texels;
        /// For each mask 1 when it is of the second one.
        fn mask_subjects(self: &Development) -> Vec<f32>;
        /// For a picture from elsewhere, in Display P3 if it `is_wide` and otherwise in sRGB; a single black pixel when it
        /// has not that many `pixels`.
        fn new_darkroom(width: u32, height: u32, pixels: Vec<u8>, is_wide: bool) -> Box<Darkroom>;
        /// Whether its pixels are in Display P3. What is drawn of them never is.
        fn is_wide(self: &Darkroom) -> bool;
        /// The light that red, green and blue add there.
        fn luminance(self: &Darkroom) -> [f32; 3];
        /// A photo that was opened in sRGB, in all the colours the server draws its edit from but without its retouching,
        /// noise reduction and sharpening. Blocks on the network.
        fn wide_room(self: &Library, key: i64) -> WideRoom;
        type SensorLight;
        /// The light behind a photo as the server has it by now; `is_held` when the room of the photo has some. Blocks on the
        /// network.
        fn light_behind(self: &Library, key: i64, is_held: bool) -> LightBehind;
        /// From elsewhere: a picture of its codes, RGBA, and the JSON of its rendering. None when one of them is no use.
        fn new_sensor_light(width: u32, height: u32, codes: Vec<u8>, rendering: &str) -> Box<SensorLight>;
        type SubjectSearch;
        fn new_subject_search() -> Box<SubjectSearch>;
        /// As `elea_library::SubjectSearch::stop`.
        fn stop(self: &SubjectSearch);
        type FoundSubject;
        /// Has the server look for what is of this kind in a photo until it is stopped, which may take minutes. Blocks on the
        /// network.
        fn find_subject(self: &Library, key: i64, kind: SubjectKind, search: &SubjectSearch) -> SubjectAnswer;
        /// From elsewhere: how much of the subject is in the cells of its `map`, and the name of that. Nothing when there are
        /// not that many `cells`.
        fn new_found_subject(
            map: &str,
            kind: SubjectKind,
            width: u32,
            height: u32,
            cells: Vec<u8>,
        ) -> Box<FoundSubject>;
        type FoundPersons;
        /// As `find_subject`, for each person in a photo.
        fn find_persons(self: &Library, key: i64, search: &SubjectSearch) -> PersonsAnswer;
        /// From elsewhere: nobody yet.
        fn new_found_persons() -> Box<FoundPersons>;
        /// Somebody whose `map` is as that of `new_found_subject`, and what is around them in parts of the photo as its file
        /// is: left, top, width and height.
        fn add(self: &mut FoundPersons, map: &str, frame: [f64; 4], width: u32, height: u32, cells: Vec<u8>);
        /// The same for a map of everyone together.
        fn add_everyone(self: &mut FoundPersons, map: &str, width: u32, height: u32, cells: Vec<u8>);
        /// How many persons there are, and whether there is a map of everyone beside them.
        fn count(self: &FoundPersons) -> usize;
        fn has_everyone(self: &FoundPersons) -> bool;
        /// For a mask of them.
        fn subject_of(self: &FoundPersons, index: u32) -> Box<FoundSubject>;
        /// Where they are in the photo as its file is, in a colour that is red, green, blue and alpha; as `area`.
        fn tint(self: &FoundPersons, index: u32, color: [u8; 4]) -> Image;
        /// From left to right as the photo lies, with pictures of them that are `aspect` times as wide as high. They are for
        /// a shape of the mask at `mask`, or with -1 for one of its own.
        fn place_persons(self: &Editor, persons: &FoundPersons, mask: i32, aspect: f64) -> Vec<PlacedPerson>;
        /// The index of who is at a point of the frame; -1 for nobody.
        fn person_at(self: &Editor, persons: &FoundPersons, x: f64, y: f64) -> i32;
        /// Lets masks in this room of its photo and in those made of it be of this subject.
        fn learn_subject(self: &Darkroom, found: &FoundSubject);
        fn learn_persons(self: &Darkroom, persons: &FoundPersons);
        /// Whether the masks that are of something found are drawn there as they were in this state of the photo.
        fn knows_subject_of(self: &Darkroom, stage: &Stage) -> bool;
        /// Makes them so with the maps of that. Blocks on the network without them.
        fn learn_subject_of(self: &Library, key: i64, room: &Darkroom, stage: &Stage) -> ErrorKind;
        /// The same photo with this light behind it, or without any.
        fn lit(self: &Darkroom, light: &SensorLight) -> Box<Darkroom>;
        /// The same with the light that is behind the photo of another room.
        fn lit_as(self: &Darkroom, other: &Darkroom) -> Box<Darkroom>;
        /// Lets masks be of the subjects that another room of the photo knows.
        fn learn_subjects_of(self: &Darkroom, other: &Darkroom);
        fn has_light(self: &Darkroom) -> bool;
        /// The codes of that light, a picture of the whole photo in a size of its own; nothing without light.
        fn codes(self: &Darkroom) -> &[u8];
        fn codes_width(self: &Darkroom) -> u32;
        fn codes_height(self: &Darkroom) -> u32;
        fn width(self: &Darkroom) -> u32;
        fn height(self: &Darkroom) -> u32;
        /// Whether it shows the retouching that goes with this light and colour.
        fn has_retouching_of(self: &Darkroom, light: &Light) -> bool;
        /// Whether it also shows what is done there about noise and sharpness.
        fn is_as(self: &Darkroom, light: &Light) -> bool;
        /// The same photo with all of that, which takes a moment.
        fn redone(self: &Darkroom, light: &Light) -> Box<Darkroom>;
        /// RGBA with 8 bits per channel and no padding between rows.
        fn pixels(self: &Darkroom) -> &[u8];
        /// The same with the retouching alone, in sRGB.
        fn healed(self: &Darkroom) -> &[u8];
        /// What is where in the photo, for evening out its light. The first call takes a while.
        fn light_map(self: &Darkroom) -> Texels;
        /// The same for its texture, its clarity and its haze.
        fn detail_map(self: &Darkroom) -> DetailMap;
        /// The same for how bright it is: that is the root of the light of a pixel times the first number plus the second.
        fn brightness_map(self: &Darkroom) -> Texels;
        /// The same for its colours: what the roots of the light of a pixel are multiplied with and what is added, for how red
        /// it is, and as many rows again for how yellow.
        fn tint_map(self: &Darkroom) -> Texels;
        /// Finds out what the one of its detail tells, which takes a while, before it is needed.
        fn survey_detail(self: &Darkroom);
        /// How much of the photo in light and colour is how bright, from dark to bright in as many parts for red, then for
        /// green and for blue, 0 to 1.
        fn histogram(self: &Darkroom, development: &Development) -> Vec<f32>;
        /// Cuts a part out of all `pixels` of a photo, RGBA and in Display P3 if they are `wide`, with the retouching that
        /// goes with this light and colour. Takes a moment. What comes of a part that is not in the photo is empty.
        fn new_excerpt(
            pixels: &[u8],
            width: u32,
            height: u32,
            wide: bool,
            light: &Light,
            part: PhotoPart,
        ) -> Box<Excerpt>;
        /// The part with its retouching alone.
        fn plain(self: &Excerpt) -> Image;
        /// The part with all of the light, but for vignette and grain. The photo is that of the room, whose development it
        /// is as well, and in its space.
        fn close_up(self: &Darkroom, excerpt: &Excerpt, light: &Light, development: &Development) -> Image;
        /// The photo in light and colour, no larger than is quick without a graphics card.
        fn drawn(self: &Darkroom, development: &Development) -> Image;
        /// The correction, then the built-in looks, then the presets as the server last sent them.
        fn style_offers(self: &Library) -> Result<Vec<StyleOffer>>;
        /// How many presets are not offered, because only a later version knows all their settings.
        fn later_presets(self: &Library) -> Result<u32>;
        /// Asks the server for the presets, which an event tells of.
        fn refresh_presets(self: &Library);
        /// Keeps light and colour as a preset, exposure and white balance only if `whole`; no group for an empty one.
        /// Blocks on the network.
        fn create_preset(self: &Library, colour: &Colour, name: &str, group: &str, whole: bool) -> Outcome;
        /// Whether light and colour are more than exposure and white balance.
        fn has_more_than_exposure(self: &Editor) -> bool;
        fn laid_style(self: &Library, editor: &Editor) -> LaidStyle;
        fn ground(self: &Editor) -> Box<Ground>;
        fn is_same(self: &Ground, other: &Ground) -> bool;
        /// `room` is that of the photo. Tiles of it are `side` pixels long. Blocks on the network.
        fn sitting(self: &Library, key: i64, ground: &Ground, room: &Darkroom, side: u32) -> Box<Sitting>;
        /// Of the offer with this id, or without a style when there is none. Blocks on the network for an imported look.
        fn fitting(self: &Library, sitting: &Sitting, id: &str) -> Box<Fitting>;
        fn problem(self: &Fitting) -> FittingProblem;
        /// Whether there is something to lay on: with a problem the style as it is, unless that is nothing.
        fn has_style(self: &Fitting) -> bool;
        /// As `fitting`, for a photo that only stands for others, each of which is fitted on its own.
        fn example(self: &Library, sitting: &Sitting, id: &str) -> Box<Fitting>;
        fn stylable(self: &Library, keys: &[i64]) -> Result<StylablePhotos>;
        /// The first of the photos whose picture to edit it on is kept here, or -1.
        fn kept_photo(self: &Library, keys: &[i64]) -> i64;
        /// Lays the style of `editor` over other photos once it is handed to `style_photos`.
        fn new_styling(editor: &Editor) -> Box<Styling>;
        /// How many photos were looked at.
        fn done(self: &Styling) -> u32;
        /// Ends it before anything is saved, unless that has happened.
        fn stop(self: &Styling);
        /// Fits the style to each of the photos, unless it is exact, and saves them all at once. Blocks on the network and
        /// takes seconds for hundreds of photos.
        fn style_photos(self: &Library, keys: &[i64], styling: &Styling) -> PhotosStyled;
        /// The middle of what is shown of the photo in all of the style, or in its own light and colour without one.
        fn tile(self: &Library, room: &Darkroom, sitting: &Sitting, fitting: &Fitting) -> Result<Image>;
        /// Lays the style on, unless there is none. It has to be fitted to the ground the photo has now.
        fn lay(self: &mut Editor, fitting: &Fitting, strength: f64);
        fn remove_style(self: &mut Editor);
        /// The style as it is instead of fitted, as strong as it was.
        fn lay_exactly(self: &mut Editor);
        fn undo(self: &mut Editor);
        fn redo(self: &mut Editor);
        /// The first is the photo as it was opened.
        fn steps(self: &Editor) -> Box<Steps>;
        /// What each of them changed.
        fn words(self: &Steps) -> Vec<Words>;
        fn stage(self: &Steps, index: u32) -> Box<Stage>;
        /// Which of them is shown.
        fn step(self: &Editor) -> u32;
        fn go_to(self: &mut Editor, index: u32);
        /// Shows the photo as it was once, unless only a later version knows how.
        fn go_back_to(self: &mut Editor, stage: &Stage);
        /// Of a photo of this size. Blocks on the network.
        fn edit_history(self: &Library, key: i64, width: u32, height: u32) -> OpenedHistory;
        /// Of what the server sends as JSON; empty when that is none.
        fn history_of(entries: &str, width: u32, height: u32) -> Box<History>;
        /// The oldest first.
        fn versions(self: &History) -> Vec<HistoryVersion>;
        /// The state of a version, or with a `step` that is not -1 of one of its steps. The original without such a one.
        fn stage_of(self: &History, version: u32, step: i32) -> Box<Stage>;
        /// The state of a version, to keep it.
        fn state_of(self: &History, version: u32) -> Box<PhotoState>;
        /// The file as it is.
        fn original_stage() -> Box<Stage>;
        fn is_same(self: &Stage, other: &Stage) -> bool;
        /// Whether this version knows all that shows.
        fn is_known(self: &Stage) -> bool;
        /// The middle of the photo as a square. `room` is that of the photo. Blocks on the network for an imported look.
        fn stage_tile(self: &Library, key: i64, room: &Darkroom, stage: &Stage, side: u32) -> Result<Image>;
        /// Whether there is something to send: a change, or an edit to have drawn once more.
        fn is_worth_saving(self: &Editor) -> bool;
        fn favorites(self: &Library) -> Result<FavoritesSummary>;
        /// Names places in German if `german`, where they have another name there.
        fn places(self: &Library, german: bool) -> Result<Vec<PlaceSummary>>;
        fn memories(self: &Library) -> Result<Vec<MemorySummary>>;
        /// From left to right; none on Immich, whose details name the people.
        fn faces(self: &Library, key: i64) -> Result<PhotoFaces>;
        /// Changes when the picture of a face does.
        fn face_version(self: &Library, id: &str) -> Result<u32>;
        /// The picture of a face by its id, or that of the person on Immich.
        fn face(self: &Library, id: &str) -> Result<Image>;
        /// The signed-in user's profile picture; fails without one.
        fn picture(self: &Library) -> Result<Image>;
        fn asset_id(self: &Library, key: i64) -> Result<String>;
        /// Blocks on the network.
        /// `german` as for `places`.
        fn details(self: &Library, key: i64, german: bool) -> DetailsResult;
        /// Tells a search apart from others.
        fn search_id(search: &PhotoSearch) -> String;
        fn search_with(id: &str) -> PhotoSearch;
        /// Blocks on the network; the results are read with a search scope.
        fn search(self: &Library, id: &str, language: &str) -> SearchResult;
        /// Blocks on the network. As `elea_library::Library::text`; what cannot be had now is an error.
        fn text(self: &Library, key: i64, find: &str, original: bool) -> Result<Vec<TextLine>>;
        /// The same for its QR codes.
        fn codes(self: &Library, key: i64, original: bool) -> Result<Vec<PhotoCode>>;
        /// A local address a media player can stream the video from, as `elea_library::Library::video_url`.
        fn video_url(self: &Library, key: i64, original: bool, extent: &VideoExtent) -> Result<String>;
        /// Whether a player got the light version of an original it decodes as well from this address. Blocks on the
        /// network.
        fn stands_in_for_original(self: &Library, url: &str) -> bool;
        /// As `video_url`, for the motion of a Live Photo; empty for other assets.
        fn live_video_url(self: &Library, key: i64) -> Result<String>;
        /// Where the map loads its tiles from, up to `{z}/{x}/{y}.png`; as `elea_library::Library::map_tiles_url`.
        fn map_tiles_url(self: &Library, language: &str, is_double: bool) -> Result<String>;
        /// Blocks on the network and the disk, and while the server makes the part of a video that is to be saved.
        /// When `control` ends it, it fails with `Cancelled`.
        fn export_original(self: &Library, key: i64, directory: &str, control: &ExportControl) -> ExportResult;
        /// How the user wanted copies last.
        fn last_copies(self: &Library) -> CopyWish;
        /// Blocks on the network, and until the server has heard of every change made here.
        fn order_copies(
            self: &Library,
            keys: &[i64],
            wish: CopyWish,
            versions: &CopiedVersions,
            control: &CopyControl,
        ) -> Box<CopyOrder>;
        /// Saves into the folder at `path`, or the only copy as the file `path`. Blocks on the network and the disk
        /// until all copies are made and saved.
        fn save_copies(
            self: &Library,
            order: &CopyOrder,
            path: &str,
            is_folder: bool,
            control: &CopyControl,
        ) -> SavedCopies;
        /// Tells the server that nobody wants the copies any more.
        fn forget_copies(self: &Library, order: &CopyOrder);
        fn queue(self: &Library) -> Result<Queue>;
        /// Empty on Immich and until the first refresh reached an Elea server.
        fn notices(self: &Library) -> Result<Notices>;
        /// Blocks on the network.
        fn mark_notice_seen(self: &Library, id: &str) -> Outcome;
        /// Says that a device of the user is no longer used for backups. Blocks on the network.
        fn retire_device(self: &Library, id: &str) -> Outcome;
        /// Blocks on the network.
        fn set_trash_notices(self: &Library, on: bool) -> Outcome;
        fn household(self: &Library) -> Result<Household>;
        /// Who has an account and is neither a member of the shared library nor invited. Blocks.
        fn invitable(self: &Library) -> PeopleResult;
        /// These change the shared library on the server and return once the library shows it; they block.
        fn create_shared_library(self: &Library, name: &str) -> Outcome;
        fn rename_shared_library(self: &Library, name: &str) -> Outcome;
        fn invite(self: &Library, user: &str) -> Outcome;
        fn answer_invitation(self: &Library, invitation: &str, accept: bool) -> Outcome;
        fn leave_shared_library(self: &Library, keep_everything: bool) -> Outcome;
        fn set_sharing_rules(self: &Library, rules: &[SharingRule]) -> Outcome;
        /// Blocks, as everything about sharing albums.
        fn album_sharing(self: &Library, album: &str) -> AlbumSharing;
        /// Who has an account and does not see the album yet.
        fn album_candidates(self: &Library, album: &str) -> PeopleResult;
        /// These change who sees an album on the server and return once the library shows it.
        /// `accepts_future_photos` is needed to share a smart album with somebody new.
        fn share_album(self: &Library, album: &str, user: &str, can_add: bool, accepts_future_photos: bool) -> Outcome;
        fn unshare_album(self: &Library, album: &str, user: &str) -> Outcome;
        fn leave_album(self: &Library, album: &str) -> Outcome;
        fn allow_album_downloads(self: &Library, album: &str, allow: bool) -> Outcome;
        fn album_links(self: &Library, album: &str) -> AlbumLinksResult;
        /// Tells the address of the new link, which nobody can look up later.
        fn create_album_link(self: &Library, album: &str, link: NewAlbumLink) -> CreatedLink;
        fn change_album_link(self: &Library, album: &str, link: &str, change: AlbumLinkChange) -> Outcome;
        fn revoke_album_link(self: &Library, album: &str, link: &str) -> Outcome;
        // The changes apply to the local library at once and reach the server in the background;
        // the outcome says whether the change was queued.
        fn set_favorite(self: &Library, keys: &[i64], favorite: bool) -> Outcome;
        fn set_archived(self: &Library, keys: &[i64], archived: bool) -> Outcome;
        fn trash(self: &Library, keys: &[i64]) -> Outcome;
        fn restore(self: &Library, keys: &[i64]) -> Outcome;
        /// Only for an action the user confirmed.
        fn delete_permanently(self: &Library, keys: &[i64]) -> Outcome;
        /// Only for an action the user confirmed.
        fn empty_trash(self: &Library) -> Outcome;
        /// Those of a new album, none.
        fn new_criteria() -> AlbumCriteria;
        /// Whether there is any; no smart album can be without.
        fn criteria_are_set(criteria: &AlbumCriteria) -> bool;
        /// Of a smart album of the user's. Blocks on the network, as whatever takes criteria.
        fn album_criteria(self: &Library, album: &str) -> CriteriaResult;
        /// Names also who is in the criteria already; `german` as for `places`.
        fn rule_choices(self: &Library, criteria: &AlbumCriteria, german: bool) -> RuleChoices;
        fn preview_criteria(self: &Library, criteria: &AlbumCriteria) -> CriteriaPreview;
        fn create_smart_album(self: &Library, name: &str, criteria: &AlbumCriteria) -> AlbumCreated;
        /// When others see the album, the user has to have accepted that they see whatever meets the criteria.
        fn set_album_criteria(
            self: &Library,
            album: &str,
            criteria: &AlbumCriteria,
            accepts_future_photos: bool,
        ) -> Outcome;
        /// Elea only, like renaming and deleting.
        fn create_album(self: &Library, name: &str) -> AlbumCreated;
        fn rename_album(self: &Library, album_id: &str, name: &str) -> Outcome;
        fn delete_album(self: &Library, album_id: &str) -> Outcome;
        fn add_to_album(self: &Library, album_id: &str, keys: &[i64]) -> AlbumChanged;
        fn remove_from_album(self: &Library, album_id: &str, keys: &[i64]) -> AlbumChanged;
        fn undo_in_album(self: &Library, undo: &str) -> Outcome;
        /// Hides photos from the user alone, with the rest of their stacks. Elea only, as all of the area.
        fn hide(self: &Library, keys: &[i64]) -> Hiding;
        fn undo_hiding(self: &Library, undo: &str) -> Outcome;
        /// Blocks on the network, as all that follows but `close_hidden`.
        fn hiding_facts(self: &Library, keys: &[i64]) -> HidingFacts;
        /// Opens the area with the password of the account and reads what is in it.
        fn open_hidden(self: &Library, password: &str) -> Outcome;
        fn is_hidden_open(self: &Library) -> bool;
        fn close_hidden(self: &Library);
        fn keep_hidden_open(self: &Library) -> Outcome;
        fn change_hidden(self: &Library, keys: &[i64], action: HiddenAction) -> Outcome;
        fn guest_summary(self: &Library) -> GuestSummary;
        /// What `load_guest_files` got: those that wait, or those the user refused.
        fn guest_files(self: &Library, refused: bool) -> GuestList;
        /// Blocks on the network, as the next.
        fn load_guest_files(self: &Library, refused: bool) -> Outcome;
        fn decide_guest_files(self: &Library, ids: &[String], decision: GuestDecision) -> Outcome;
        fn forget_guest_files(self: &Library);
        /// Has an album of the user's shown by the asset with this key, or by the one the server picks when it is
        /// negative. Elea only.
        fn set_album_cover(self: &Library, album_id: &str, key: i64) -> Outcome;
        /// Pins something after all others, or takes its pin away. Elea only.
        fn set_pinned(self: &Library, pin: &Pin, pinned: bool) -> Outcome;
        /// Right before the first of `before`, or to the end when it is empty. Elea only.
        fn move_pin(self: &Library, pin: &Pin, before: &[Pin]) -> Outcome;
        fn set_description(self: &Library, key: i64, description: &str) -> Outcome;
        /// Shows the stack of the asset as this one, for everyone who sees the library.
        fn set_key_photo(self: &Library, key: i64) -> Outcome;
        /// Blocks on the network.
        fn capture_times(self: &Library, keys: &[i64]) -> CaptureTimes;
        /// Whose names begin with `name`, the best match first. Blocks on the network.
        /// `german` as for `places`.
        fn find_places(self: &Library, name: &str, german: bool) -> PlacesResult;
        /// Corrections go to the server at once and return when the library shows them; they block.
        fn correct(self: &Library, keys: &[i64], correction: &Correction) -> Corrected;
        fn undo_corrections(self: &Library, commands: Vec<String>) -> Outcome;
        /// Into the shared library, or back into the personal one; all of them or none.
        fn move_to_library(self: &Library, keys: &[i64], shared: bool) -> MoveResult;
        /// Empty when the city is unknown; `german` as for `places`.
        fn place(self: &Library, key: i64, german: bool) -> Result<String>;
        /// Empty when the asset has no thumbhash.
        fn placeholder(self: &Library, key: i64) -> Result<Image>;
        /// Changes when the images of the asset do; 0 when it is not there.
        fn version(self: &Library, key: i64) -> Result<u32>;
        fn image(self: &Library, key: i64, size: ImageSize) -> Result<Rendition>;
        /// As far as the cache alone gives it, or what stands in for it; never asks the server.
        fn kept_image(self: &Library, key: i64, size: ImageSize) -> Result<Rendition>;
        fn originals(self: &Library, key: i64) -> Result<Originals>;
        /// A photo without its edit.
        fn original(self: &Library, key: i64) -> Result<Image>;
        /// The file a photo came with an edit of, as it was taken.
        fn untouched(self: &Library, key: i64) -> Result<File>;
        /// All pixels of what a photo shows, or with `unedited` of what it is without its edit: its own file if that is of
        /// one of these MIME types and no RAW, or else what the server makes of it.
        fn full_size(self: &Library, key: i64, unedited: bool, types: &[String]) -> FullSize;
    }
}

// SAFETY: implementations of `EventSink::deliver` are const and must be callable from any thread,
// as documented in `events.h`.
unsafe impl Send for ffi::EventSink {}
// SAFETY: as above.
unsafe impl Sync for ffi::EventSink {}

pub struct Library(elea_library::Library);

pub struct Editor(
    elea_library::Editor,
    /// What the server found in the photo since it was opened, for masks of that: one of each kind at most.
    Vec<elea_library::MaskSubject>,
);

pub struct Light {
    base: Base,
    adjustments: elea_library::Adjustments,
    /// Those that change something.
    masks: Vec<Mask>,
    retouching: Retouching,
}

pub struct Colour(elea_library::Colour);
pub struct Finish(elea_library::Finish);
pub struct Grain {
    pattern: Option<elea_library::GrainPattern>,
    size: (u32, u32),
}

pub struct ExportControl(elea_library::ExportControl);

fn new_export_control() -> Box<ExportControl> {
    Box::new(ExportControl(elea_library::ExportControl::default()))
}

impl ExportControl {
    fn stop(&self) {
        self.0.stop();
    }

    fn stop_waiting(&self) {
        self.0.stop_waiting();
    }

    fn waits(&self) -> bool {
        self.0.waits()
    }
}

pub struct CopyControl(elea_library::CopyControl);

fn new_copy_control() -> Box<CopyControl> {
    Box::new(CopyControl(elea_library::CopyControl::default()))
}

impl CopyControl {
    fn stop(&self) {
        self.0.stop();
    }

    fn progress(&self) -> ffi::CopyingProgress {
        let elea_library::CopyingProgress { total, made, fetched, part } = self.0.progress();
        ffi::CopyingProgress { total, made, fetched, part }
    }
}

pub struct CopyOrder(elea_library::Result<elea_library::CopyOrder>);

impl CopyOrder {
    fn error(&self) -> ffi::ErrorKind {
        self.0.as_ref().err().map_or(ffi::ErrorKind::None, |error| error_kind(error.kind()))
    }

    fn file_name(&self) -> String {
        self.0.as_ref().ok().and_then(|order| order.file_name()).unwrap_or_default().to_owned()
    }
}

pub struct Darkroom(elea_library::Darkroom);

pub struct Development(elea_library::Development);

pub struct SensorLight(Option<elea_library::SensorLight>);

pub struct FoundSubject(Option<elea_library::FoundSubject>);

pub struct SubjectSearch(elea_library::SubjectSearch);

fn new_subject_search() -> Box<SubjectSearch> {
    Box::new(SubjectSearch(elea_library::SubjectSearch::default()))
}

impl SubjectSearch {
    fn stop(&self) {
        self.0.stop();
    }
}

/// `None` of a part that is not in its photo.
pub struct Excerpt(Option<elea_library::Excerpt>);

pub struct Ground(elea_library::Ground);

pub struct Sitting(elea_library::Sitting);

pub struct Fitting(elea_library::Fitting);

pub struct Styling {
    style: Option<elea_library::EditStyle>,
    run: elea_library::Styling,
}

fn new_styling(editor: &Editor) -> Box<Styling> {
    Box::new(Styling { style: editor.0.style(), run: elea_library::Styling::default() })
}

impl Styling {
    fn done(&self) -> u32 {
        u32::try_from(self.run.done()).unwrap_or(u32::MAX)
    }

    fn stop(&self) {
        self.run.stop();
    }
}

pub struct History(Vec<elea_library::Version>);

pub struct Steps(Vec<(elea_library::Words, elea_library::Stage)>);

pub struct Stage(elea_library::Stage);

fn open_library(data: &str, cache: &str, sink: cxx::UniquePtr<ffi::EventSink>) -> elea_library::Result<Box<Library>> {
    let paths = elea_library::Paths { data: PathBuf::from(data), cache: PathBuf::from(cache) };
    let events: elea_library::EventSink = Box::new(move |event| {
        let Some(sink) = sink.as_ref() else { return };
        let mut read = "";
        let (kind, error, message) = match &event {
            elea_library::Event::Changed => (ffi::EventKind::Changed, ffi::ErrorKind::None, ""),
            elea_library::Event::RefreshStarted => (ffi::EventKind::RefreshStarted, ffi::ErrorKind::None, ""),
            elea_library::Event::RefreshFinished => (ffi::EventKind::RefreshFinished, ffi::ErrorKind::None, ""),
            elea_library::Event::RefreshFailed(kind, message) => {
                (ffi::EventKind::RefreshFailed, error_kind(*kind), message.as_str())
            }
            elea_library::Event::AccountChanged => (ffi::EventKind::AccountChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::QueueChanged => (ffi::EventKind::QueueChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::ChangeFailed(kind, message) => {
                (ffi::EventKind::ChangeFailed, error_kind(*kind), message.as_str())
            }
            elea_library::Event::SavedUnnamed(kind) => (ffi::EventKind::SavedUnnamed, error_kind(*kind), ""),
            elea_library::Event::LeftOut(_) => (ffi::EventKind::LeftOut, ffi::ErrorKind::None, ""),
            elea_library::Event::NoticesChanged => (ffi::EventKind::NoticesChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::SharingChanged => (ffi::EventKind::SharingChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::HiddenChanged => (ffi::EventKind::HiddenChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::GuestsChanged => (ffi::EventKind::GuestsChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::PresetsChanged => (ffi::EventKind::PresetsChanged, ffi::ErrorKind::None, ""),
            elea_library::Event::AlbumRead(album, problem) => {
                read = album;
                let (error, message) = problem
                    .as_ref()
                    .map_or((ffi::ErrorKind::None, ""), |(kind, message)| (error_kind(*kind), message.as_str()));
                (ffi::EventKind::AlbumRead, error, message)
            }
        };
        let count = if let elea_library::Event::LeftOut(count) = &event { *count } else { 0 };
        sink.deliver(kind, error, message, u32::try_from(count).unwrap_or(u32::MAX), read);
    });
    let library = elea_library::Library::open_for(paths, Box::new(elea_library::SystemSecrets), events, Subjects::All)?;
    Ok(Box::new(Library(library)))
}

impl Library {
    fn account(&self) -> ffi::Account {
        account(self.0.account())
    }

    fn sign_in(&self, server: &str, api_key: &str, read_only: bool) -> ffi::SignInResult {
        sign_in_result(self.0.sign_in(server, api_key, read_only))
    }

    fn sign_in_elea(&self, server: &str, username: &str, password: &str, device_name: &str) -> ffi::SignInResult {
        sign_in_result(self.0.sign_in_elea(server, username, password, device_name))
    }

    fn sign_in_elea_with_browser(
        &self,
        server: &str,
        device_name: &str,
        done: &str,
        refused: &str,
        opener: &ffi::BrowserOpener,
    ) -> ffi::SignInResult {
        let pages = elea_library::BrowserPages { done: done.to_owned(), refused: refused.to_owned() };
        sign_in_result(self.0.sign_in_elea_with_browser(server, device_name, &pages, |url| opener.open(url)))
    }

    fn cancel_browser_sign_in(&self) {
        self.0.cancel_browser_sign_in();
    }

    fn sign_out(&self) -> ffi::Outcome {
        outcome(self.0.sign_out())
    }

    fn refresh(&self) {
        self.0.refresh();
    }

    fn refresh_members(&self, scope: &ffi::Scope) {
        // Only a collection can be unknown, and it has no members to fetch.
        if let Ok(scope) = scope.try_into() {
            self.0.refresh_members(&scope);
        }
    }

    fn timeline(&self, scope: &ffi::Scope) -> elea_library::Result<Vec<ffi::AssetRow>> {
        Ok(self.0.timeline(&scope.try_into()?)?.into_iter().map(Into::into).collect())
    }

    fn assets(&self, keys: &[i64]) -> elea_library::Result<Vec<ffi::AssetRow>> {
        Ok(self.0.assets(keys)?.into_iter().map(Into::into).collect())
    }

    fn photo_size(&self, key: i64) -> elea_library::Result<ffi::PhotoSize> {
        let (width, height) = self.0.photo_size(key)?.unwrap_or_default();
        Ok(ffi::PhotoSize { width, height })
    }

    fn nearby(&self, key: i64) -> ffi::NearbyPhotos {
        match self.0.nearby(key) {
            Ok(keys) => ffi::NearbyPhotos { error: ffi::ErrorKind::None, message: String::new(), keys },
            Err(error) => {
                ffi::NearbyPhotos { error: error_kind(error.kind()), message: error.to_string(), keys: Vec::new() }
            }
        }
    }

    fn stack(&self, scope: &ffi::Scope, key: i64) -> elea_library::Result<ffi::Stack> {
        let members = self.0.stack(&scope.try_into()?, key)?;
        let key_photo = members.iter().find(|member| member.is_key).map_or(-1, |member| member.asset.key);
        Ok(ffi::Stack { photos: members.into_iter().map(|member| member.asset.into()).collect(), key_photo })
    }

    fn with_stacks(&self, scope: &ffi::Scope, keys: &[i64]) -> elea_library::Result<Vec<i64>> {
        self.0.with_stacks(&scope.try_into()?, keys)
    }

    fn library_filter(&self) -> ffi::LibraryFilter {
        match self.0.library_filter() {
            elea_library::LibraryFilter::All => ffi::LibraryFilter::All,
            elea_library::LibraryFilter::Personal => ffi::LibraryFilter::Personal,
            elea_library::LibraryFilter::Shared => ffi::LibraryFilter::Shared,
        }
    }

    fn set_library_filter(&self, filter: ffi::LibraryFilter) {
        self.0.set_library_filter(match filter {
            ffi::LibraryFilter::Personal => elea_library::LibraryFilter::Personal,
            ffi::LibraryFilter::Shared => elea_library::LibraryFilter::Shared,
            _ => elea_library::LibraryFilter::All,
        });
    }

    fn has_shared_library(&self) -> elea_library::Result<bool> {
        self.0.has_shared_library()
    }

    fn origin(&self, key: i64) -> elea_library::Result<ffi::Origin> {
        Ok(match self.0.origin(key)? {
            Some(origin) => ffi::Origin {
                known: true,
                shared: origin.shared,
                library_name: origin.library_name.unwrap_or_default(),
                contributor: origin.contributor.unwrap_or_default(),
            },
            None => ffi::Origin::default(),
        })
    }

    fn whereabouts(&self, keys: &[i64]) -> elea_library::Result<ffi::Whereabouts> {
        let place = self.0.whereabouts(keys)?;
        Ok(ffi::Whereabouts { personal: place.personal, shared: place.shared, others: place.others })
    }

    fn set_video_codecs(&self, codecs: &str) {
        self.0.set_video_codecs(codecs);
    }

    fn albums(&self) -> elea_library::Result<Vec<ffi::AlbumSummary>> {
        Ok(self
            .0
            .albums()?
            .into_iter()
            .map(|album| ffi::AlbumSummary {
                id: album.id,
                name: album.name,
                count: album.count,
                cover: album.cover.unwrap_or(-1),
                cover_chosen: album.is_cover_chosen,
                has_start: album.start.is_some(),
                start: album.start.unwrap_or_default(),
                has_end: album.end.is_some(),
                end: album.end.unwrap_or_default(),
                shared: album.shared,
                role: album_role(album.role),
                owner: album.owner.unwrap_or_default(),
                members: album.members,
                smart: album.is_smart,
                lacks_criteria: album.lacks_criteria,
                read: album.is_read,
            })
            .collect())
    }

    fn open_album(&self, id: &str) {
        self.0.open_album(id);
    }

    fn close_album(&self, id: &str) {
        self.0.close_album(id);
    }

    fn album_entry(&self, album: &str, key: i64) -> elea_library::Result<ffi::AlbumEntry> {
        Ok(self.0.album_entry(album, key)?.map_or_else(ffi::AlbumEntry::default, |entry| {
            let (width, height) = entry.size.unwrap_or_default();
            ffi::AlbumEntry {
                known: true,
                album_only: entry.is_album_only,
                added_by: entry.added_by.unwrap_or_default(),
                dated: entry.taken_at.is_some(),
                taken_at: entry.taken_at.unwrap_or_default(),
                width,
                height,
            }
        }))
    }

    fn album_order(&self, id: &str) -> elea_library::Result<ffi::AlbumOrder> {
        Ok(match self.0.album_order(id)? {
            elea_library::AlbumOrder::Oldest => ffi::AlbumOrder::Oldest,
            elea_library::AlbumOrder::Newest => ffi::AlbumOrder::Newest,
            elea_library::AlbumOrder::Added => ffi::AlbumOrder::Added,
        })
    }

    fn set_album_order(&self, id: &str, order: ffi::AlbumOrder) -> ffi::Outcome {
        outcome(self.0.set_album_order(
            id,
            match order {
                ffi::AlbumOrder::Newest => elea_library::AlbumOrder::Newest,
                ffi::AlbumOrder::Added => elea_library::AlbumOrder::Added,
                _ => elea_library::AlbumOrder::Oldest,
            },
        ))
    }

    fn collections(&self) -> elea_library::Result<ffi::Collections> {
        let elea_library::Collections { all, is_told, tells_contents, is_complete } = self.0.collections()?;
        let state = match (&all, is_told) {
            (Some(_), _) => ffi::CollectionsState::Known,
            (None, Some(false)) => ffi::CollectionsState::Untold,
            (None, _) => ffi::CollectionsState::Incomplete,
        };
        let summary = |elea_library::CollectionSummary { collection, count, cover }| ffi::CollectionSummary {
            id: elea_library::collection_key(collection),
            count,
            cover,
        };
        Ok(ffi::Collections {
            state,
            tells_contents,
            complete: is_complete,
            all: all.unwrap_or_default().into_iter().map(summary).collect(),
        })
    }

    fn pins(&self) -> elea_library::Result<ffi::Pins> {
        let pins = self.0.pins()?;
        Ok(ffi::Pins { offered: pins.is_some(), all: pins.unwrap_or_default().into_iter().map(Into::into).collect() })
    }

    fn trips(&self, german: bool) -> elea_library::Result<Vec<ffi::Trip>> {
        let trip = |trip: elea_library::Trip| {
            let (place, countries) = match trip.destination {
                Some(elea_library::Destination::City { name, de } | elea_library::Destination::Region { name, de }) => {
                    (de.filter(|_| german).unwrap_or(name), Vec::new())
                }
                Some(elea_library::Destination::Countries { country_codes }) => (String::new(), country_codes),
                None => (String::new(), Vec::new()),
            };
            ffi::Trip {
                id: trip.id,
                name: trip.name.unwrap_or_default(),
                hidden: trip.is_hidden,
                place,
                countries,
                from: trip.from,
                to: trip.to,
                count: trip.count,
                cover: trip.cover,
            }
        };
        Ok(self.0.trips()?.into_iter().map(trip).collect())
    }

    fn rename_trip(&self, trip: &str, name: &str) -> ffi::Outcome {
        outcome(self.0.rename_trip(trip, name))
    }

    fn hide_trip(&self, trip: &str, hidden: bool) -> ffi::Outcome {
        outcome(self.0.hide_trip(trip, hidden))
    }

    fn set_pinned(&self, pin: &ffi::Pin, pinned: bool) -> ffi::Outcome {
        let change = if pinned { elea_library::Library::pin } else { elea_library::Library::unpin };
        outcome(pin.try_into().and_then(|pin| change(&self.0, &pin)))
    }

    fn move_pin(&self, pin: &ffi::Pin, before: &[ffi::Pin]) -> ffi::Outcome {
        let before = before.first().map(TryInto::try_into).transpose();
        outcome(before.and_then(|before| self.0.move_pin(&pin.try_into()?, before.as_ref())))
    }

    fn people(&self) -> elea_library::Result<Vec<ffi::PersonSummary>> {
        Ok(self.0.people()?.into_iter().map(Into::into).collect())
    }

    fn all_people(&self) -> elea_library::Result<Vec<ffi::PersonSummary>> {
        Ok(self.0.all_people()?.into_iter().map(Into::into).collect())
    }

    fn faces_of(&self, person: &str) -> elea_library::Result<Vec<String>> {
        self.0.faces_of(person)
    }

    fn people_status(&self) -> ffi::PeopleStatus {
        let (error, message, status) = match self.0.people_status() {
            Ok(status) => (ffi::ErrorKind::None, String::new(), Some(status)),
            Err(error) => (error_kind(error.kind()), error.to_string(), None),
        };
        ffi::PeopleStatus {
            error,
            message,
            enabled: status.is_some_and(|status| status.enabled),
            admin: status.is_some_and(|status| status.admin),
            suggestions: status.map_or(0, |status| status.suggestions),
        }
    }

    fn people_suggestions(&self) -> ffi::PeopleSuggestions {
        let (error, message, suggestions) = match self.0.people_suggestions() {
            Ok(suggestions) => (ffi::ErrorKind::None, String::new(), suggestions),
            Err(error) => (error_kind(error.kind()), error.to_string(), elea_library::PeopleSuggestions::default()),
        };
        let faces = |suggested: elea_library::SuggestedFaces| ffi::SuggestedFaces {
            person: suggested.person.into(),
            faces: suggested.faces,
            count: suggested.count,
        };
        let alike =
            |pair: elea_library::AlikePeople| ffi::AlikePeople { one: pair.one.into(), other: pair.other.into() };
        ffi::PeopleSuggestions {
            error,
            message,
            faces: suggestions.faces.into_iter().map(faces).collect(),
            alike: suggestions.alike.into_iter().map(alike).collect(),
        }
    }

    fn rename_person(&self, person: &str, name: &str) -> ffi::PeopleEdit {
        people_edit(self.0.rename_person(person, name))
    }

    fn hide_person(&self, person: &str, hidden: bool) -> ffi::PeopleEdit {
        people_edit(self.0.hide_person(person, hidden))
    }

    fn set_person_cover(&self, person: &str, face: &str) -> ffi::Outcome {
        outcome(self.0.set_person_cover(person, face))
    }

    fn merge_people(&self, person: &str, other: &str) -> ffi::PeopleEdit {
        people_edit(self.0.merge_people(person, &[other.to_owned()]))
    }

    fn create_person(&self, faces: &ffi::FaceChoice, name: &str) -> ffi::PeopleEdit {
        people_edit(self.0.create_person(&faces.into(), name))
    }

    fn assign_faces(&self, person: &str, faces: &ffi::FaceChoice) -> ffi::PeopleEdit {
        people_edit(self.0.assign_faces(person, &faces.into()))
    }

    fn reject_faces(&self, person: &str, faces: &ffi::FaceChoice) -> ffi::PeopleEdit {
        people_edit(self.0.reject_faces(person, &faces.into()))
    }

    fn keep_people_apart(&self, person: &str, other: &str) -> ffi::PeopleEdit {
        people_edit(self.0.keep_people_apart(person, other))
    }

    fn undo_people_edit(&self, undo: &str) -> ffi::Outcome {
        outcome(self.0.undo_people_edit(undo))
    }

    fn add_face(&self, key: i64, place: &ffi::FacePlace, geometry: &str, person: &str, name: &str) -> ffi::PeopleEdit {
        let whose = if person.is_empty() {
            elea_library::Whose::New(name.to_owned())
        } else {
            elea_library::Whose::Person(person.to_owned())
        };
        people_edit(self.0.add_face(key, place.into(), named(geometry), whose))
    }

    fn move_face(&self, face: &str, place: &ffi::FacePlace, geometry: &str) -> ffi::PeopleEdit {
        people_edit(self.0.move_face(face, place.into(), named(geometry)))
    }

    fn dismiss_face(&self, face: &str) -> ffi::PeopleEdit {
        people_edit(self.0.dismiss_face(face))
    }

    fn faces(&self, key: i64) -> elea_library::Result<ffi::PhotoFaces> {
        let shown = self.0.faces(key)?;
        let faces = shown.faces.into_iter().map(|face| {
            let (person_id, name) = face.person.map(|person| (person.id, person.name)).unwrap_or_default();
            let elea_library::FacePlace { left, top, width, height } = face.place;
            ffi::Face {
                id: face.id,
                person_id,
                name,
                place: ffi::FacePlace { left, top, width, height },
                drawn: face.drawn,
            }
        });
        Ok(ffi::PhotoFaces {
            geometry: shown.geometry.unwrap_or_default(),
            takes_frames: shown.takes_frames,
            faces: faces.collect(),
        })
    }

    fn face_version(&self, id: &str) -> elea_library::Result<u32> {
        self.0.face_version(id)
    }

    fn turn(&self, keys: &[i64], quarters: u8) -> ffi::PhotosEdited {
        photos_edited(self.0.turn(keys, quarters))
    }

    fn reset_edits(&self, keys: &[i64]) -> ffi::PhotosEdited {
        photos_edited(self.0.reset_edits(keys))
    }

    fn copy_colour_of(&self, key: i64) -> elea_library::Result<bool> {
        self.0.copy_colour_of(key)
    }

    fn has_copied_colour(&self) -> bool {
        self.0.has_copied_colour()
    }

    fn paste_colour_into(&self, keys: &[i64]) -> ffi::PhotosEdited {
        photos_edited(self.0.paste_colour_into(keys))
    }

    fn undo_edits(&self, undo: &str) -> ffi::Outcome {
        outcome(self.0.undo_edits(undo))
    }

    fn contents(&self, key: i64) -> elea_library::Result<ffi::PhotoContents> {
        Ok(contents::shown(self.0.contents(key)?))
    }

    fn deny_content(&self, keys: &[i64], content: ffi::PhotoContent) -> ffi::PhotosEdited {
        contents::corrected(contents::known(content).and_then(|content| self.0.deny_content(keys, content)))
    }

    fn recognise(&self, key: i64, shows: &[ffi::PhotoContent]) -> ffi::PhotosEdited {
        let shows = shows.iter().map(|&content| contents::known(content)).collect::<elea_library::Result<Vec<_>>>();
        contents::corrected(shows.and_then(|shows| self.0.recognise(key, &shows)))
    }

    fn undo_contents(&self, undo: &str) -> ffi::Outcome {
        outcome(self.0.undo_contents(undo))
    }

    fn labels(&self, key: i64) -> elea_library::Result<ffi::PhotoLabels> {
        let labels = self.0.labels(key)?;
        let known = labels.is_some();
        let elea_library::Labels { stars, keywords } = labels.unwrap_or_default();
        Ok(ffi::PhotoLabels { known, stars: stars.unwrap_or_default(), keywords })
    }

    fn tells_labels(&self) -> elea_library::Result<bool> {
        self.0.tells_labels()
    }

    fn keywords(&self) -> elea_library::Result<Vec<String>> {
        self.0.keywords()
    }

    fn rate(&self, key: i64, stars: u8) -> ffi::Outcome {
        outcome(self.0.rate(key, Some(stars).filter(|&stars| stars > 0)))
    }

    fn label(&self, key: i64, keyword: &str, belongs: bool) -> ffi::Outcome {
        outcome(self.0.label(key, keyword, belongs))
    }

    fn label_shares(&self, keys: &[i64]) -> elea_library::Result<ffi::LabelShares> {
        self.0.label_shares(keys).map(labels::shares)
    }

    fn relabel(&self, keys: &[i64], change: &ffi::LabelChange) -> ffi::PhotosEdited {
        labels::changed(self.0.relabel(keys, &labels::change(change)))
    }

    fn undo_labels(&self, undo: &str) -> ffi::LabelsRestored {
        labels::restored(self.0.undo_labels(undo))
    }

    fn collection_progress(&self) -> ffi::CollectionProgress {
        contents::progress(self.0.collection_progress())
    }

    fn edit_summary(&self, key: i64) -> elea_library::Result<ffi::EditSummary> {
        let summary = self.0.edit_summary(key)?;
        let status = match summary.status {
            elea_library::EditStatus::None => ffi::EditStatus::None,
            elea_library::EditStatus::Ready => ffi::EditStatus::Ready,
            elea_library::EditStatus::Pending => ffi::EditStatus::Pending,
            elea_library::EditStatus::Failed => ffi::EditStatus::Failed,
        };
        Ok(ffi::EditSummary { status, later: summary.later, shown: summary.shown })
    }

    fn open_editor(&self, key: i64) -> ffi::OpenedEditor {
        match self.0.editor(key).and_then(|editor| Ok((editor, self.0.darkroom(key)?))) {
            Ok((mut editor, mut room)) => {
                if let Some(light) = self.0.kept_light(key) {
                    room = room.lit(Some(light));
                    editor.start_from_light();
                }
                ffi::OpenedEditor {
                    error: ffi::ErrorKind::None,
                    message: String::new(),
                    editor: Box::new(Editor(editor, Vec::new())),
                    room: Box::new(Darkroom(room)),
                }
            }
            Err(error) => ffi::OpenedEditor {
                error: error_kind(error.kind()),
                message: error.to_string(),
                editor: new_editor(1, 1),
                room: new_darkroom(0, 0, Vec::new(), false),
            },
        }
    }

    fn wide_room(&self, key: i64) -> ffi::WideRoom {
        let of = |state| ffi::WideRoom { state, room: new_darkroom(0, 0, Vec::new(), false) };
        match self.0.wide_room(key) {
            elea_library::WideRoom::Ready(room) => {
                ffi::WideRoom { state: ffi::WideState::Ready, room: Box::new(Darkroom(*room)) }
            }
            elea_library::WideRoom::Making => of(ffi::WideState::Making),
            elea_library::WideRoom::None => of(ffi::WideState::None),
        }
    }

    fn light_behind(&self, key: i64, is_held: bool) -> ffi::LightBehind {
        use elea_library::LightBehind;
        let (state, light) = match self.0.light_behind(key, is_held) {
            LightBehind::Ready(light) => (ffi::LightState::Ready, Some(light)),
            LightBehind::Making => (ffi::LightState::Making, None),
            LightBehind::Same => (ffi::LightState::Same, None),
            LightBehind::Refused => (ffi::LightState::Refused, None),
            LightBehind::Unknown => (ffi::LightState::Unknown, None),
        };
        ffi::LightBehind { state, light: Box::new(SensorLight(light)) }
    }

    fn find_subject(&self, key: i64, kind: ffi::SubjectKind, search: &SubjectSearch) -> ffi::SubjectAnswer {
        use elea_library::SubjectAnswer;
        let (state, error, found) = match self.0.find_subject(key, kind.into(), &search.0) {
            Ok(SubjectAnswer::Found(found)) => (ffi::SubjectState::Found, ffi::ErrorKind::None, Some(found)),
            Ok(SubjectAnswer::NothingClear) => (ffi::SubjectState::NothingClear, ffi::ErrorKind::None, None),
            Ok(SubjectAnswer::Stopped) => (ffi::SubjectState::Stopped, ffi::ErrorKind::None, None),
            Err(error) => (ffi::SubjectState::Failed, error_kind(error.kind()), None),
        };
        ffi::SubjectAnswer { state, error, subject: Box::new(FoundSubject(found)) }
    }

    fn find_persons(&self, key: i64, search: &SubjectSearch) -> ffi::PersonsAnswer {
        use elea_library::PersonsAnswer;
        let (state, error, found) = match self.0.find_persons(key, &search.0) {
            Ok(PersonsAnswer::Found(found)) => (ffi::SubjectState::Found, ffi::ErrorKind::None, FoundPersons(found)),
            Ok(PersonsAnswer::Stopped) => (ffi::SubjectState::Stopped, ffi::ErrorKind::None, FoundPersons::default()),
            Err(error) => (ffi::SubjectState::Failed, error_kind(error.kind()), FoundPersons::default()),
        };
        ffi::PersonsAnswer { state, error, persons: Box::new(found) }
    }

    fn learn_subject_of(&self, key: i64, room: &Darkroom, stage: &Stage) -> ffi::ErrorKind {
        let learnt = self.0.learn_subject(key, &room.0, stage.0.masks());
        learnt.err().map_or(ffi::ErrorKind::None, |error| error_kind(error.kind()))
    }

    fn edit_history(&self, key: i64, width: u32, height: u32) -> ffi::OpenedHistory {
        match self.0.edit_history(key, (width, height)) {
            Ok(versions) => ffi::OpenedHistory {
                error: ffi::ErrorKind::None,
                message: String::new(),
                history: Box::new(History(versions)),
            },
            Err(error) => ffi::OpenedHistory {
                error: error_kind(error.kind()),
                message: error.to_string(),
                history: Box::new(History(Vec::new())),
            },
        }
    }

    fn stage_tile(&self, key: i64, room: &Darkroom, stage: &Stage, side: u32) -> elea_library::Result<ffi::Image> {
        Ok(image(self.0.stage_tile(key, &room.0, &stage.0, side)?))
    }

    fn save_edit(&self, key: i64, editor: &Editor) -> ffi::PhotosEdited {
        photos_edited(self.0.save_edit(key, &editor.0, None))
    }

    fn kept_image(&self, key: i64, size: ffi::ImageSize) -> elea_library::Result<ffi::Rendition> {
        Ok(rendition(self.0.kept_image(key, image_size(size))?))
    }

    fn originals(&self, key: i64) -> elea_library::Result<ffi::Originals> {
        let elea_library::Originals { unedited, untouched, map } = self.0.originals(key)?;
        Ok(ffi::Originals { unedited, untouched: untouched.unwrap_or_default(), map: matrix(&map) })
    }

    fn original(&self, key: i64) -> elea_library::Result<ffi::Image> {
        Ok(image(self.0.original(key)?))
    }

    fn untouched(&self, key: i64) -> elea_library::Result<ffi::File> {
        let (bytes, mime_type) = self.0.untouched(key)?;
        Ok(ffi::File { bytes, mime_type })
    }

    fn full_size(&self, key: i64, unedited: bool, types: &[String]) -> ffi::FullSize {
        use elea_library::FullSize;
        use ffi::FullSizeState as State;
        let (state, error, file) = match self.0.full_size(key, unedited, types) {
            Ok(FullSize::File(file)) => (State::Ready, ffi::ErrorKind::None, file),
            Ok(FullSize::Making) => (State::Making, ffi::ErrorKind::None, Vec::new()),
            Ok(FullSize::NotDrawn) => (State::NotDrawn, ffi::ErrorKind::None, Vec::new()),
            Err(error) => (State::Failed, error_kind(error.kind()), Vec::new()),
        };
        ffi::FullSize { state, error, file }
    }

    fn copy_colour(&self, editor: &Editor) -> bool {
        self.0.copy_colour(&editor.0)
    }

    fn paste_colour(&self, editor: &mut Editor) -> bool {
        self.0.paste_colour(&mut editor.0)
    }

    fn develop(&self, room: &Darkroom, light: &Light, fine: bool) -> Box<Development> {
        Box::new(Development(self.0.development(&room.0, light.base, &light.adjustments, &light.masks, fine)))
    }

    fn style_offers(&self) -> elea_library::Result<Vec<ffi::StyleOffer>> {
        Ok(self.0.offers()?.iter().map(style_offer).collect())
    }

    fn later_presets(&self) -> elea_library::Result<u32> {
        Ok(u32::try_from(self.0.later_presets()?).unwrap_or(u32::MAX))
    }

    fn refresh_presets(&self) {
        self.0.refresh_presets();
    }

    fn create_preset(&self, colour: &Colour, name: &str, group: &str, whole: bool) -> ffi::Outcome {
        outcome(self.0.create_preset(&colour.0, name, named(group), whole))
    }

    fn laid_style(&self, editor: &Editor) -> ffi::LaidStyle {
        let style = editor.0.style();
        let laid = style.as_ref();
        // Unreadable offers are none, which whatever lists them reports.
        let offer = laid.and_then(|style| self.0.offer_of(style).ok().flatten());
        ffi::LaidStyle {
            offer: offer.unwrap_or_default(),
            name: versions::style_name(laid),
            is_exact: laid.is_some_and(|style| style.exact),
            can_change_strength: editor.0.can_change_strength(),
        }
    }

    fn sitting(&self, key: i64, ground: &Ground, room: &Darkroom, side: u32) -> Box<Sitting> {
        Box::new(Sitting(self.0.sitting(key, &ground.0, &room.0, side)))
    }

    fn fitting(&self, sitting: &Sitting, id: &str) -> Box<Fitting> {
        let fitting = self.0.fitting(&sitting.0, id).ok().flatten();
        Box::new(Fitting(fitting.unwrap_or(elea_library::Fitting { style: None, problem: None })))
    }

    fn example(&self, sitting: &Sitting, id: &str) -> Box<Fitting> {
        let fitting = self.0.example(&sitting.0, id).ok().flatten();
        Box::new(Fitting(fitting.unwrap_or(elea_library::Fitting { style: None, problem: None })))
    }

    fn stylable(&self, keys: &[i64]) -> elea_library::Result<ffi::StylablePhotos> {
        let elea_library::Stylable { photos, videos, later, others } = self.0.stylable(keys)?;
        let count = |count| u32::try_from(count).unwrap_or(u32::MAX);
        Ok(ffi::StylablePhotos { photos, videos: count(videos), later: count(later), others: count(others) })
    }

    fn kept_photo(&self, keys: &[i64]) -> i64 {
        // Unreadable ones are none, which opening the photo reports.
        self.0.kept_photo(keys).ok().flatten().unwrap_or(-1)
    }

    fn style_photos(&self, keys: &[i64], styling: &Styling) -> ffi::PhotosStyled {
        let styled = styling.style.as_ref().map(|style| self.0.style_photos(keys, style, &styling.run)).transpose();
        let styled = styled.map(|styled| styled.flatten().unwrap_or_default());
        let missed = styled.as_ref().map_or(&[][..], |styled| &styled.missed);
        let missed =
            missed.iter().map(|&(key, problem)| ffi::MissedPhoto { key, problem: fitting_problem(Some(problem)) });
        ffi::PhotosStyled { missed: missed.collect(), edited: photos_edited(styled.map(|styled| styled.edited)) }
    }

    fn tile(&self, room: &Darkroom, sitting: &Sitting, fitting: &Fitting) -> elea_library::Result<ffi::Image> {
        Ok(image(self.0.tile(&room.0, &sitting.0, fitting.0.style.as_ref())?))
    }

    fn favorites(&self) -> elea_library::Result<ffi::FavoritesSummary> {
        let elea_library::FavoritesSummary { count, cover } = self.0.favorites()?;
        Ok(ffi::FavoritesSummary { count, cover: cover.unwrap_or_default() })
    }

    fn places(&self, german: bool) -> elea_library::Result<Vec<ffi::PlaceSummary>> {
        let regions = |place: &elea_library::PlaceSummary| {
            let german = place.german.as_ref().and_then(|names| names.region.clone());
            place.region.clone().into_iter().chain(german).collect()
        };
        Ok(self
            .0
            .places()?
            .into_iter()
            .map(|place| ffi::PlaceSummary {
                region_names: regions(&place),
                city_names: [&place.city]
                    .into_iter()
                    .chain(place.german.as_ref().map(|names| &names.city))
                    .cloned()
                    .collect(),
                name: place.german.filter(|_| german).map_or_else(|| place.city.clone(), |names| names.city),
                city: place.city,
                country: place.country.unwrap_or_default(),
                country_code: place.country_code.unwrap_or_default(),
                count: place.count,
                cover: place.cover,
                has_location: place.location.is_some(),
                latitude: place.location.map_or(0.0, |location| location.latitude),
                longitude: place.location.map_or(0.0, |location| location.longitude),
            })
            .collect())
    }

    fn memories(&self) -> elea_library::Result<Vec<ffi::MemorySummary>> {
        Ok(self
            .0
            .memories()?
            .into_iter()
            .map(|memory| ffi::MemorySummary {
                id: memory.id,
                kind: match memory.kind {
                    elea_library::MemoryKind::OnThisDay => ffi::MemoryKind::OnThisDay,
                    elea_library::MemoryKind::Birthday => ffi::MemoryKind::Birthday,
                    elea_library::MemoryKind::Other => ffi::MemoryKind::Other,
                },
                year: memory.year,
                shown_at: memory.shown_at,
                shown_from: memory.shown_from,
                person_name: memory.person_name.unwrap_or_default(),
                count: memory.count,
                cover: memory.cover.unwrap_or(-1),
            })
            .collect())
    }

    fn face(&self, person_id: &str) -> elea_library::Result<ffi::Image> {
        self.0.face(person_id).map(image)
    }

    fn picture(&self) -> elea_library::Result<ffi::Image> {
        self.0.picture().map(image)
    }

    fn asset_id(&self, key: i64) -> elea_library::Result<String> {
        self.0.asset_id(key)
    }

    fn details(&self, key: i64, german: bool) -> ffi::DetailsResult {
        match self.0.details(key) {
            Ok(details) => ffi::DetailsResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                details: self::details(details, german),
            },
            Err(error) => ffi::DetailsResult {
                error: error_kind(error.kind()),
                message: error.to_string(),
                details: ffi::Details::default(),
            },
        }
    }

    fn search(&self, id: &str, language: &str) -> ffi::SearchResult {
        match self.0.search(id, language, SEARCH_RESULTS) {
            Ok(found) => ffi::SearchResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                texts: found.notes.into_iter().map(text::found).collect(),
                pictures: text::pictures(found.pictures),
            },
            Err(error) => ffi::SearchResult {
                error: error_kind(error.kind()),
                message: error.to_string(),
                texts: Vec::new(),
                pictures: ffi::PictureSearch::Searched,
            },
        }
    }

    fn text(&self, key: i64, find: &str, original: bool) -> elea_library::Result<Vec<ffi::TextLine>> {
        Ok(self.0.text(key, find, original)?.into_iter().map(text::line).collect())
    }

    fn codes(&self, key: i64, original: bool) -> elea_library::Result<Vec<ffi::PhotoCode>> {
        Ok(self.0.codes(key, original)?.into_iter().map(text::code).collect())
    }

    fn queue(&self) -> elea_library::Result<ffi::Queue> {
        let queue = self.0.queue()?;
        let (held_up, message) = match queue.held_up {
            Some((kind, message)) => (error_kind(kind), message),
            None => (ffi::ErrorKind::None, String::new()),
        };
        Ok(ffi::Queue { pending: queue.pending, held_up, message })
    }

    fn notices(&self) -> elea_library::Result<ffi::Notices> {
        let notices = self.0.notices()?;
        Ok(ffi::Notices {
            alerts: notices.alerts.into_iter().map(alert).collect(),
            albums: notices
                .albums
                .into_iter()
                .map(|shared| ffi::SharedAlbum {
                    id: shared.id,
                    album: shared.album,
                    name: shared.name,
                    owner: shared.owner,
                    role: album_role(shared.role),
                    created_at: shared.created_at,
                    seen: shared.seen,
                })
                .collect(),
            guests: notices
                .guests
                .into_iter()
                .map(|notice| ffi::GuestNotice {
                    id: notice.id,
                    count: notice.count,
                    guest: notice.guest,
                    others: notice.others,
                    expires_at: notice.expires_at.unwrap_or_default(),
                    updated_at: notice.updated_at,
                    seen: notice.seen,
                })
                .collect(),
            entries: notices
                .entries
                .into_iter()
                .map(|notice| ffi::Notice {
                    id: notice.id,
                    trashed_by: notice.trashed_by,
                    updated_at: notice.updated_at,
                    seen: notice.seen,
                    count: notice.count,
                    deleted: notice.deleted,
                    trashed: notice.trashed,
                    previews: notice.previews,
                })
                .collect(),
            unseen: notices.unseen,
            settings_known: notices.trashed.is_some(),
            trashed: notices.trashed.unwrap_or_default(),
        })
    }

    fn mark_notice_seen(&self, id: &str) -> ffi::Outcome {
        outcome(self.0.mark_notice_seen(id))
    }

    fn retire_device(&self, id: &str) -> ffi::Outcome {
        outcome(self.0.retire_device(id))
    }

    fn set_trash_notices(&self, on: bool) -> ffi::Outcome {
        outcome(self.0.set_trash_notices(on))
    }

    fn household(&self) -> elea_library::Result<ffi::Household> {
        let household = self.0.household()?;
        let member = household.library.is_some();
        let (name, members) = household.library.map(|library| (library.name, library.members)).unwrap_or_default();
        Ok(ffi::Household {
            member,
            name,
            members: members
                .into_iter()
                .map(|member| ffi::Member { name: member.name, is_user: member.is_user })
                .collect(),
            received: household.received.into_iter().map(Into::into).collect(),
            sent: household.sent.into_iter().map(Into::into).collect(),
            rules_known: household.rules.is_some(),
            rules: household.rules.unwrap_or_default().into_iter().map(Into::into).collect(),
        })
    }

    fn invitable(&self) -> ffi::PeopleResult {
        people_result(self.0.invitable())
    }

    fn create_shared_library(&self, name: &str) -> ffi::Outcome {
        outcome(self.0.create_shared_library(name))
    }

    fn rename_shared_library(&self, name: &str) -> ffi::Outcome {
        outcome(self.0.rename_shared_library(name))
    }

    fn invite(&self, user: &str) -> ffi::Outcome {
        outcome(self.0.invite(user))
    }

    fn answer_invitation(&self, invitation: &str, accept: bool) -> ffi::Outcome {
        outcome(self.0.answer_invitation(invitation, accept))
    }

    fn leave_shared_library(&self, keep_everything: bool) -> ffi::Outcome {
        outcome(self.0.leave_shared_library(keep_everything))
    }

    fn set_sharing_rules(&self, rules: &[ffi::SharingRule]) -> ffi::Outcome {
        let rules: Vec<elea_library::SharingRule> = rules.iter().copied().map(Into::into).collect();
        outcome(self.0.set_sharing_rules(&rules))
    }

    fn album_sharing(&self, album: &str) -> ffi::AlbumSharing {
        match self.0.album_sharing(album) {
            Ok(sharing) => ffi::AlbumSharing {
                error: ffi::ErrorKind::None,
                message: String::new(),
                owner: ffi::Member { name: sharing.owner.name, is_user: sharing.owner.is_user },
                members: sharing.members.into_iter().map(Into::into).collect(),
                allows_downloads: sharing.allows_downloads,
                shareable: sharing.is_shareable,
            },
            Err(error) => ffi::AlbumSharing {
                error: error_kind(error.kind()),
                message: error.to_string(),
                owner: ffi::Member { name: String::new(), is_user: false },
                members: Vec::new(),
                allows_downloads: false,
                shareable: false,
            },
        }
    }

    fn album_candidates(&self, album: &str) -> ffi::PeopleResult {
        people_result(self.0.album_candidates(album))
    }

    fn share_album(&self, album: &str, user: &str, can_add: bool, accepts_future_photos: bool) -> ffi::Outcome {
        outcome(self.0.share_album(album, user, can_add, accepts_future_photos))
    }

    fn unshare_album(&self, album: &str, user: &str) -> ffi::Outcome {
        outcome(self.0.unshare_album(album, user))
    }

    fn leave_album(&self, album: &str) -> ffi::Outcome {
        outcome(self.0.leave_album(album))
    }

    fn allow_album_downloads(&self, album: &str, allow: bool) -> ffi::Outcome {
        outcome(self.0.allow_album_downloads(album, allow))
    }

    fn album_links(&self, album: &str) -> ffi::AlbumLinksResult {
        match self.0.album_links(album) {
            Ok(found) => ffi::AlbumLinksResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                links: found.links.into_iter().map(Into::into).collect(),
                shareable: found.is_shareable,
                refuses_guests: found.guests_may_add == Some(false),
            },
            Err(error) => ffi::AlbumLinksResult {
                error: error_kind(error.kind()),
                message: error.to_string(),
                links: Vec::new(),
                shareable: false,
                refuses_guests: false,
            },
        }
    }

    fn create_album_link(&self, album: &str, link: ffi::NewAlbumLink) -> ffi::CreatedLink {
        match self.0.create_album_link(album, link.into()) {
            Ok(address) => ffi::CreatedLink { error: ffi::ErrorKind::None, message: String::new(), address },
            Err(error) => {
                ffi::CreatedLink { error: error_kind(error.kind()), message: error.to_string(), address: String::new() }
            }
        }
    }

    fn change_album_link(&self, album: &str, link: &str, change: ffi::AlbumLinkChange) -> ffi::Outcome {
        outcome(self.0.change_album_link(album, link, change.into()))
    }

    fn revoke_album_link(&self, album: &str, link: &str) -> ffi::Outcome {
        outcome(self.0.revoke_album_link(album, link))
    }

    fn set_favorite(&self, keys: &[i64], favorite: bool) -> ffi::Outcome {
        outcome(self.0.set_favorite(keys, favorite))
    }

    fn set_archived(&self, keys: &[i64], archived: bool) -> ffi::Outcome {
        outcome(self.0.set_archived(keys, archived))
    }

    fn trash(&self, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.trash(keys))
    }

    fn restore(&self, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.restore(keys))
    }

    fn delete_permanently(&self, keys: &[i64]) -> ffi::Outcome {
        outcome(self.0.delete_permanently(keys))
    }

    fn empty_trash(&self) -> ffi::Outcome {
        outcome(self.0.empty_trash())
    }

    fn album_criteria(&self, album: &str) -> ffi::CriteriaResult {
        criteria::told(self.0.album_criteria(album))
    }

    fn rule_choices(&self, criteria: &ffi::AlbumCriteria, german: bool) -> ffi::RuleChoices {
        let found = AlbumCriteria::try_from(criteria).and_then(|criteria| self.0.rule_choices(&criteria.rule));
        criteria::choices(found, german)
    }

    fn preview_criteria(&self, criteria: &ffi::AlbumCriteria) -> ffi::CriteriaPreview {
        criteria::preview(criteria.try_into().and_then(|criteria| self.0.preview_criteria(&criteria)))
    }

    fn create_smart_album(&self, name: &str, criteria: &ffi::AlbumCriteria) -> ffi::AlbumCreated {
        album_created(criteria.try_into().and_then(|criteria| self.0.create_smart_album(name, &criteria)))
    }

    fn set_album_criteria(
        &self,
        album: &str,
        criteria: &ffi::AlbumCriteria,
        accepts_future_photos: bool,
    ) -> ffi::Outcome {
        let criteria = criteria.try_into();
        outcome(criteria.and_then(|criteria| self.0.set_album_criteria(album, &criteria, accepts_future_photos)))
    }

    fn create_album(&self, name: &str) -> ffi::AlbumCreated {
        album_created(self.0.create_album(name))
    }

    fn rename_album(&self, album_id: &str, name: &str) -> ffi::Outcome {
        outcome(self.0.rename_album(album_id, name))
    }

    fn delete_album(&self, album_id: &str) -> ffi::Outcome {
        outcome(self.0.delete_album(album_id))
    }

    fn add_to_album(&self, album_id: &str, keys: &[i64]) -> ffi::AlbumChanged {
        album_changed(self.0.add_to_album(album_id, keys))
    }

    fn remove_from_album(&self, album_id: &str, keys: &[i64]) -> ffi::AlbumChanged {
        album_changed(self.0.remove_from_album(album_id, keys))
    }

    fn undo_in_album(&self, undo: &str) -> ffi::Outcome {
        outcome(self.0.undo_in_album(undo))
    }

    fn hide(&self, keys: &[i64]) -> ffi::Hiding {
        let (error, message, undo) = match self.0.hide(keys) {
            Ok(undo) => (ffi::ErrorKind::None, String::new(), undo),
            Err(error) => (error_kind(error.kind()), error.to_string(), String::new()),
        };
        ffi::Hiding { error, message, undo }
    }

    fn undo_hiding(&self, undo: &str) -> ffi::Outcome {
        outcome(self.0.undo_hiding(undo))
    }

    fn hiding_facts(&self, keys: &[i64]) -> ffi::HidingFacts {
        let (error, message, facts) = match self.0.hiding_facts(keys) {
            Ok(facts) => (ffi::ErrorKind::None, String::new(), facts),
            Err(error) => (error_kind(error.kind()), error.to_string(), elea_library::HidingFacts::default()),
        };
        let elea_library::HidingFacts { along, in_shared_library: shared, leaving_albums } = facts;
        ffi::HidingFacts { error, message, along, shared, leaving_albums }
    }

    fn open_hidden(&self, password: &str) -> ffi::Outcome {
        outcome(self.0.open_hidden(password))
    }

    fn is_hidden_open(&self) -> bool {
        self.0.is_hidden_open()
    }

    fn close_hidden(&self) {
        self.0.close_hidden();
    }

    fn keep_hidden_open(&self) -> ffi::Outcome {
        outcome(self.0.keep_hidden_open())
    }

    fn change_hidden(&self, keys: &[i64], action: ffi::HiddenAction) -> ffi::Outcome {
        let action = match action {
            ffi::HiddenAction::Unhide => elea_library::HiddenAction::Unhide,
            ffi::HiddenAction::Trash => elea_library::HiddenAction::Trash,
            ffi::HiddenAction::Restore => elea_library::HiddenAction::Restore,
            ffi::HiddenAction::Delete => elea_library::HiddenAction::Delete,
            _ => return outcome(Err(elea_library::Error::Unsupported)),
        };
        outcome(self.0.change_hidden(keys, action))
    }

    fn guest_summary(&self) -> ffi::GuestSummary {
        let summary = self.0.guest_summary();
        ffi::GuestSummary {
            is_known: summary.is_some(),
            enabled: summary.is_some_and(|summary| summary.enabled),
            waiting: summary.map_or(0, |summary| summary.waiting),
            refused: summary.map_or(0, |summary| summary.refused),
        }
    }

    fn guest_files(&self, refused: bool) -> ffi::GuestList {
        let list = self.0.guest_files(guest_filter(refused));
        ffi::GuestList {
            files: list.files.into_iter().map(guest_file).collect(),
            batches: list.batches.into_iter().map(guest_batch).collect(),
            is_known: list.is_known,
            is_current: list.is_current,
        }
    }

    fn load_guest_files(&self, refused: bool) -> ffi::Outcome {
        outcome(self.0.load_guest_files(guest_filter(refused)))
    }

    fn decide_guest_files(&self, ids: &[String], decision: ffi::GuestDecision) -> ffi::Outcome {
        let decision = match decision {
            ffi::GuestDecision::Accept => elea_library::GuestDecision::Accept,
            ffi::GuestDecision::Refuse => elea_library::GuestDecision::Refuse,
            ffi::GuestDecision::Restore => elea_library::GuestDecision::Restore,
            ffi::GuestDecision::Delete => elea_library::GuestDecision::Delete,
            // cxx lets the other side make up a value.
            _ => return outcome(Err(elea_library::Error::Unsupported)),
        };
        outcome(self.0.decide_guest_files(ids, decision))
    }

    fn forget_guest_files(&self) {
        self.0.forget_guest_files();
    }

    fn set_album_cover(&self, album_id: &str, key: i64) -> ffi::Outcome {
        outcome(self.0.set_album_cover(album_id, Some(key).filter(|key| *key >= 0)))
    }

    fn set_description(&self, key: i64, description: &str) -> ffi::Outcome {
        outcome(self.0.set_description(key, description))
    }

    fn set_key_photo(&self, key: i64) -> ffi::Outcome {
        outcome(self.0.set_key_photo(key))
    }

    fn capture_times(&self, keys: &[i64]) -> ffi::CaptureTimes {
        capture_times(self.0.capture_times(keys))
    }

    fn find_places(&self, name: &str, german: bool) -> ffi::PlacesResult {
        let (error, message, places) = match self.0.find_places(name) {
            Ok(places) => (ffi::ErrorKind::None, String::new(), places),
            Err(error) => (error_kind(error.kind()), error.to_string(), Vec::new()),
        };
        let places = places.into_iter().map(|place| {
            let (city, region) = in_language(place.german.filter(|_| german), (Some(place.city), place.region));
            ffi::FoundPlace {
                city,
                region,
                country_code: place.country_code,
                latitude: place.location.latitude,
                longitude: place.location.longitude,
            }
        });
        ffi::PlacesResult { error, message, places: places.collect() }
    }

    fn correct(&self, keys: &[i64], correction: &ffi::Correction) -> ffi::Corrected {
        corrected(correction.try_into().and_then(|correction| self.0.correct(keys, correction)))
    }

    #[expect(clippy::needless_pass_by_value, reason = "cxx passes a list of strings by value")]
    fn undo_corrections(&self, commands: Vec<String>) -> ffi::Outcome {
        outcome(self.0.undo_corrections(&commands))
    }

    fn move_to_library(&self, keys: &[i64], shared: bool) -> ffi::MoveResult {
        match self.0.move_to_library(keys, shared) {
            Ok(moved) => ffi::MoveResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                keys: moved.keys,
                reversible: moved.reversible,
            },
            Err(error) => ffi::MoveResult {
                error: error_kind(error.kind()),
                message: error.to_string(),
                keys: Vec::new(),
                reversible: false,
            },
        }
    }

    fn trim(&self, key: i64, start_ms: u64, end_ms: u64) -> ffi::PhotosEdited {
        photos_edited(self.0.trim(key, elea_library::VideoTrim { start_ms, end_ms }))
    }

    fn untrim(&self, key: i64) -> ffi::PhotosEdited {
        photos_edited(self.0.untrim(key))
    }

    fn undo_trim(&self, undo: &str) -> ffi::Outcome {
        outcome(self.0.undo_trim(undo))
    }

    fn trimming(&self, key: i64) -> elea_library::Result<ffi::Trimming> {
        self.0.trimming(key).map(|trimming| trims::trimming(&trimming))
    }

    fn trim_history(&self, key: i64) -> ffi::TrimHistory {
        trims::history(self.0.trim_history(key))
    }

    fn video_extent(&self, key: i64) -> elea_library::Result<ffi::VideoExtent> {
        self.0.video_extent(key).map(trims::extent)
    }

    fn video_url(&self, key: i64, original: bool, extent: &ffi::VideoExtent) -> elea_library::Result<String> {
        self.0.video_url(key, original, trims::asked(extent))
    }

    fn stands_in_for_original(&self, url: &str) -> bool {
        // Without an answer there is no choice to offer.
        self.0.stands_in_for_original(url).unwrap_or_default()
    }

    fn live_video_url(&self, key: i64) -> elea_library::Result<String> {
        Ok(self.0.live_video_url(key)?.unwrap_or_default())
    }

    fn map_tiles_url(&self, language: &str, is_double: bool) -> elea_library::Result<String> {
        self.0.map_tiles_url(language, is_double)
    }

    fn export_original(&self, key: i64, directory: &str, control: &ExportControl) -> ffi::ExportResult {
        match self.0.export_original(key, &PathBuf::from(directory), &control.0) {
            Ok(path) => ffi::ExportResult {
                error: ffi::ErrorKind::None,
                message: String::new(),
                path: path.to_string_lossy().into_owned(),
            },
            Err(error) => {
                ffi::ExportResult { error: error_kind(error.kind()), message: error.to_string(), path: String::new() }
            }
        }
    }

    fn last_copies(&self) -> ffi::CopyWish {
        let elea_library::LastCopies { longest_side, text } = self.0.last_copies();
        ffi::CopyWish { longest_side: longest_side.unwrap_or_default(), keep_place: false, text }
    }

    fn order_copies(
        &self,
        keys: &[i64],
        wish: ffi::CopyWish,
        versions: &CopiedVersions,
        control: &CopyControl,
    ) -> Box<CopyOrder> {
        let wish = elea_library::CopyWish {
            longest_side: Some(wish.longest_side).filter(|&side| side > 0),
            keep_place: wish.keep_place,
            text: Some(wish.text).filter(|text| !text.is_empty()),
            versions: versions.0.clone(),
        };
        Box::new(CopyOrder(self.0.order_copies(keys, &wish, &control.0)))
    }

    fn save_copies(&self, order: &CopyOrder, path: &str, is_folder: bool, control: &CopyControl) -> ffi::SavedCopies {
        let order = match &order.0 {
            Ok(order) => order,
            Err(error) => {
                return ffi::SavedCopies {
                    error: error_kind(error.kind()),
                    message: error.to_string(),
                    files: Vec::new(),
                    missing: 0,
                };
            }
        };
        let path = PathBuf::from(path);
        let target =
            if is_folder { elea_library::CopyTarget::Folder(path) } else { elea_library::CopyTarget::File(path) };
        let saved = self.0.save_copies(order, &target, &control.0);
        ffi::SavedCopies {
            error: saved.error.as_ref().map_or(ffi::ErrorKind::None, |error| error_kind(error.kind())),
            message: saved.error.map(|error| error.to_string()).unwrap_or_default(),
            files: saved.files.iter().map(|file| file.to_string_lossy().into_owned()).collect(),
            missing: u32::try_from(saved.missing).unwrap_or(u32::MAX),
        }
    }

    fn forget_copies(&self, order: &CopyOrder) {
        if let Ok(order) = &order.0 {
            self.0.forget_copies(order);
        }
    }

    fn place(&self, key: i64, german: bool) -> elea_library::Result<String> {
        let names = self.0.place(key)?;
        Ok(names.map(|names| names.german.filter(|_| german).unwrap_or(names.city)).unwrap_or_default())
    }

    fn placeholder(&self, key: i64) -> elea_library::Result<ffi::Image> {
        Ok(self.0.placeholder(key)?.map_or_else(empty_image, image))
    }

    fn version(&self, key: i64) -> elea_library::Result<u32> {
        self.0.version(key)
    }

    fn image(&self, key: i64, size: ffi::ImageSize) -> elea_library::Result<ffi::Rendition> {
        Ok(rendition(self.0.image(key, image_size(size))?))
    }
}

/// Row by row.
fn matrix(map: &Projection) -> [f64; 9] {
    let rows = map.rows();
    std::array::from_fn(|index| rows[index / 3][index % 3])
}

fn new_editor(width: u32, height: u32) -> Box<Editor> {
    Box::new(Editor(elea_library::Editor::of((width, height)), Vec::new()))
}

impl Editor {
    fn state(&self) -> ffi::EditorState {
        let state = self.0.state();
        ffi::EditorState {
            width: state.width,
            height: state.height,
            placing: matrix(&state.placing),
            straighten: state.straighten,
            frame_width: state.frame_width,
            frame_height: state.frame_height,
            crop_left: state.crop.left,
            crop_top: state.crop.top,
            crop_width: state.crop.width,
            crop_height: state.crop.height,
            pixel_width: state.pixel_width,
            pixel_height: state.pixel_height,
            ratio: match state.ratio {
                elea_library::Ratio::Free => ffi::CropRatio::Free,
                elea_library::Ratio::Original => ffi::CropRatio::Original,
                elea_library::Ratio::Square => ffi::CropRatio::Square,
                elea_library::Ratio::FourToThree => ffi::CropRatio::FourToThree,
                elea_library::Ratio::ThreeToTwo => ffi::CropRatio::ThreeToTwo,
                elea_library::Ratio::SixteenToNine => ffi::CropRatio::SixteenToNine,
            },
            upright: state.upright,
            has_orientation: state.has_orientation,
            plain: state.plain,
            unsaved: state.unsaved,
            can_undo: state.can_undo,
            can_redo: state.can_redo,
        }
    }

    fn turn(&mut self, quarters: u8) {
        self.0.turn(quarters);
    }

    fn mirror(&mut self) {
        self.0.mirror();
    }

    fn straighten(&mut self, degrees: f64) {
        self.0.straighten(degrees);
    }

    fn level(&mut self, room: &Darkroom, tilts: bool) -> ffi::Levelling {
        match self.0.level(&room.0, tilts) {
            elea_library::Levelling::Changed => ffi::Levelling::Changed,
            elea_library::Levelling::Level => ffi::Levelling::Level,
            elea_library::Levelling::Unclear => ffi::Levelling::Unclear,
        }
    }

    fn takes_ratio(&self, ratio: ffi::CropRatio) -> bool {
        self.0.takes_ratio(ratio.into())
    }

    fn set_ratio(&mut self, ratio: ffi::CropRatio) {
        self.0.set_ratio(ratio.into());
    }

    fn set_upright(&mut self, upright: bool) {
        self.0.set_upright(upright);
    }

    fn grab(&mut self) {
        self.0.grab();
    }

    fn drag(&mut self, side_x: i8, side_y: i8, x: f64, y: f64) {
        self.0.drag(elea_library::Grip { x: side_x, y: side_y }, x, y);
    }

    fn settle(&mut self) {
        self.0.settle();
    }

    fn reset(&mut self) {
        self.0.reset();
    }

    fn undo(&mut self) {
        self.0.undo();
    }

    fn redo(&mut self) {
        self.0.redo();
    }

    fn steps(&self) -> Box<Steps> {
        Box::new(Steps(self.0.stages()))
    }

    fn step(&self) -> u32 {
        u32::try_from(self.0.stage()).unwrap_or(u32::MAX)
    }

    fn go_to(&mut self, index: u32) {
        self.0.go_to(at(index));
    }

    fn go_back_to(&mut self, stage: &Stage) {
        self.0.go_back_to(&stage.0);
    }

    fn has_more_than_exposure(&self) -> bool {
        self.0.has_more_than_exposure()
    }

    fn ground(&self) -> Box<Ground> {
        Box::new(Ground(self.0.ground()))
    }

    fn lay(&mut self, fitting: &Fitting, strength: f64) {
        if let Some(style) = &fitting.0.style {
            self.0.lay(style.clone(), strength);
        }
    }

    fn remove_style(&mut self) {
        self.0.remove_style();
    }

    fn lay_exactly(&mut self) {
        self.0.lay_exactly();
    }

    fn amount(&self, setting: ffi::LightSetting, index: u8) -> f64 {
        match setting {
            ffi::LightSetting::Strength => self.0.strength(),
            ffi::LightSetting::TiltVertical => self.0.state().tilt.vertical,
            ffi::LightSetting::TiltHorizontal => self.0.state().tilt.horizontal,
            _ => self.0.amount(of_index(setting, index)),
        }
    }

    fn set_amount(&mut self, setting: ffi::LightSetting, index: u8, value: f64) {
        match setting {
            ffi::LightSetting::Strength => self.0.set_strength(value),
            ffi::LightSetting::TiltVertical => self.0.tilt(Tilt::Vertical, value),
            ffi::LightSetting::TiltHorizontal => self.0.tilt(Tilt::Horizontal, value),
            _ => self.0.set_amount(of_index(setting, index), value),
        }
    }

    fn pick_white(&mut self, room: &Darkroom, x: f64, y: f64) -> ffi::Pick {
        picked(self.0.pick_white(&room.0, [x, y]))
    }

    fn aim(&mut self, room: &Darkroom, x: f64, y: f64, part: ffi::LightSetting) -> ffi::AimedRanges {
        let aim = match of_index(part, 0) {
            elea_library::Setting::Range(_, part) => self.0.aim(&room.0, [x, y], part),
            _ => None,
        };
        let beside = aim.and_then(|aim| aim.beside).map(|(range, _)| range);
        ffi::AimedRanges { range: place(aim.map(|aim| aim.range)), beside: place(beside) }
    }

    fn move_aimed(&mut self, by: f64) {
        self.0.move_aimed(by);
    }

    fn has_section(&self, section: ffi::LightSection) -> bool {
        self.0.has_section(section.into())
    }

    fn reset_section(&mut self, section: ffi::LightSection) {
        self.0.reset_section(section.into());
    }

    fn curve(&self, channel: ffi::CurveChannel) -> Vec<ffi::Spot> {
        self.0.curve(channel.into()).into_iter().map(|point| ffi::Spot { x: point.x, y: point.y }).collect()
    }

    fn curve_line(&self, channel: ffi::CurveChannel) -> Vec<ffi::Spot> {
        self.0.curve_line(channel.into()).into_iter().map(|point| ffi::Spot { x: point.x, y: point.y }).collect()
    }

    fn move_point(&mut self, channel: ffi::CurveChannel, index: u8, x: f64, y: f64) {
        self.0.move_point(channel.into(), index.into(), x, y);
    }

    fn add_point(&mut self, channel: ffi::CurveChannel, x: f64, y: f64) -> i32 {
        place(self.0.add_point(channel.into(), x, y))
    }

    fn split_curve(&mut self, channel: ffi::CurveChannel) -> i32 {
        place(self.0.split_curve(channel.into()))
    }

    fn remove_point(&mut self, channel: ffi::CurveChannel, index: u8) {
        self.0.remove_point(channel.into(), index.into());
    }

    fn veil(&self, width: u32, height: u32) -> ffi::Image {
        self.0.veil((width, height)).map_or_else(empty_image, image)
    }

    fn light(&self) -> Box<Light> {
        let masks = self.0.masks().iter().filter(|mask| !mask.adjustments.is_neutral()).cloned().collect();
        let (adjustments, retouching) = (self.0.adjustments().clone(), self.0.retouching().clone());
        Box::new(Light { base: self.0.base(), adjustments, masks, retouching })
    }

    fn colour(&self) -> Box<Colour> {
        Box::new(Colour(self.0.colour().clone()))
    }

    fn start_from_light(&mut self) {
        self.0.start_from_light();
    }

    fn leave_light(&mut self) {
        self.0.leave_light();
    }

    fn finish(&self) -> Box<Finish> {
        Box::new(Finish(self.0.finish()))
    }

    fn is_worth_saving(&self) -> bool {
        self.0.is_worth_saving()
    }
}

impl Finish {
    fn grain(&self, width: u32, height: u32) -> Box<Grain> {
        let size = (width, height);
        Box::new(Grain { pattern: self.0.grain(size), size })
    }

    fn draw(&self, pixels: &[u8], width: u32, height: u32, grain: &Grain) -> ffi::Image {
        let picture = elea_library::Image { width, height, pixels: pixels.to_vec() };
        self.0.draw(picture, grain.size, grain.pattern.as_ref()).map_or_else(|_| empty_image(), image)
    }

    fn busiest(&self, room: &Darkroom) -> ffi::Spot {
        let (x, y) = self.0.busiest(&room.0);
        ffi::Spot { x, y }
    }
}

impl Excerpt {
    fn plain(&self) -> ffi::Image {
        self.0.as_ref().map_or_else(empty_image, |excerpt| image(excerpt.plain()))
    }
}

impl Grain {
    fn texels(&self) -> &[u8] {
        self.pattern.as_ref().map_or(&[], elea_library::GrainPattern::texels)
    }
}

fn limits(setting: ffi::LightSetting) -> ffi::Limits {
    match setting {
        ffi::LightSetting::Strength => return ffi::Limits { least: 0.0, greatest: 100.0, neutral: 100.0 },
        ffi::LightSetting::TiltVertical | ffi::LightSetting::TiltHorizontal => {
            return ffi::Limits { least: -MAX_TILT, greatest: MAX_TILT, neutral: 0.0 };
        }
        _ => {}
    }
    let setting = of_index(setting, 0);
    let (least, greatest) = setting.limits();
    ffi::Limits { least, greatest, neutral: setting.neutral() }
}

fn of_index(setting: ffi::LightSetting, index: u8) -> elea_library::Setting {
    use elea_library::{ColorPart, Setting};
    let index = index.into();
    match setting {
        ffi::LightSetting::Contrast => Setting::Contrast,
        ffi::LightSetting::Highlights => Setting::Highlights,
        ffi::LightSetting::Shadows => Setting::Shadows,
        ffi::LightSetting::Whites => Setting::Whites,
        ffi::LightSetting::Blacks => Setting::Blacks,
        ffi::LightSetting::EvenLight => Setting::EvenLight,
        ffi::LightSetting::Temperature => Setting::Temperature,
        ffi::LightSetting::Tint => Setting::Tint,
        ffi::LightSetting::Vibrance => Setting::Vibrance,
        ffi::LightSetting::Saturation => Setting::Saturation,
        ffi::LightSetting::Texture => Setting::Texture,
        ffi::LightSetting::Clarity => Setting::Clarity,
        ffi::LightSetting::Dehaze => Setting::Dehaze,
        ffi::LightSetting::Sharpness => Setting::Sharpness,
        ffi::LightSetting::SharpnessRadius => Setting::SharpnessRadius,
        ffi::LightSetting::SharpnessProtection => Setting::SharpnessProtection,
        ffi::LightSetting::Noise => Setting::Noise,
        ffi::LightSetting::ColorNoise => Setting::ColorNoise,
        ffi::LightSetting::Vignette => Setting::Vignette,
        ffi::LightSetting::VignetteMidpoint => Setting::VignetteMidpoint,
        ffi::LightSetting::VignetteFeather => Setting::VignetteFeather,
        ffi::LightSetting::VignetteRoundness => Setting::VignetteRoundness,
        ffi::LightSetting::Grain => Setting::Grain,
        ffi::LightSetting::GrainSize => Setting::GrainSize,
        ffi::LightSetting::GrainRoughness => Setting::GrainRoughness,
        ffi::LightSetting::RangeHue => Setting::Range(index, ColorPart::Hue),
        ffi::LightSetting::RangeSaturation => Setting::Range(index, ColorPart::Saturation),
        ffi::LightSetting::RangeLuminance => Setting::Range(index, ColorPart::Luminance),
        ffi::LightSetting::ToneHue => Setting::Tone(index, ColorPart::Hue),
        ffi::LightSetting::ToneSaturation => Setting::Tone(index, ColorPart::Saturation),
        ffi::LightSetting::ToneLuminance => Setting::Tone(index, ColorPart::Luminance),
        ffi::LightSetting::Balance => Setting::Balance,
        ffi::LightSetting::Blending => Setting::Blending,
        // C++ sees an enum of numbers, so any may come; exposure is the first of them.
        _ => Setting::Exposure,
    }
}

/// -1 for none.
fn place(index: Option<usize>) -> i32 {
    index.and_then(|index| i32::try_from(index).ok()).unwrap_or(-1)
}

impl From<ffi::CurveChannel> for elea_library::Channel {
    fn from(channel: ffi::CurveChannel) -> Self {
        match channel {
            ffi::CurveChannel::Red => Self::Red,
            ffi::CurveChannel::Green => Self::Green,
            ffi::CurveChannel::Blue => Self::Blue,
            _ => Self::All,
        }
    }
}

impl From<ffi::LightSection> for elea_library::Section {
    fn from(section: ffi::LightSection) -> Self {
        match section {
            ffi::LightSection::Ranges => Self::Ranges,
            ffi::LightSection::Grading => Self::Grading,
            _ => Self::Curves,
        }
    }
}

/// How many of the best matches a search keeps.
const SEARCH_RESULTS: u32 = 250;

/// How many texels a row of a table has.
const TABLE_ROW: usize = 512;

const fn space(is_wide: bool) -> Space {
    if is_wide { Space::DisplayP3 } else { Space::Srgb }
}

fn new_darkroom(width: u32, height: u32, pixels: Vec<u8>, is_wide: bool) -> Box<Darkroom> {
    let is_whole = !pixels.is_empty() && u64::from(width) * u64::from(height) * 4 == pixels.len() as u64;
    let picture = if is_whole {
        elea_library::Image { width, height, pixels }
    } else {
        elea_library::Image { width: 1, height: 1, pixels: vec![0, 0, 0, 255] }
    };
    Box::new(Darkroom(elea_library::Darkroom::scaled(picture, 1.0, space(is_wide))))
}

fn new_sensor_light(width: u32, height: u32, codes: Vec<u8>, rendering: &str) -> Box<SensorLight> {
    let is_whole = !codes.is_empty() && u64::from(width) * u64::from(height) * 4 == codes.len() as u64;
    let codes = is_whole.then_some(elea_library::Image { width, height, pixels: codes });
    let light = codes.and_then(|codes| elea_library::SensorLight::told(codes, rendering.as_bytes()).ok());
    Box::new(SensorLight(light))
}

fn new_found_subject(map: &str, kind: ffi::SubjectKind, width: u32, height: u32, cells: Vec<u8>) -> Box<FoundSubject> {
    let subject = elea_library::MaskSubject { map: map.to_owned(), kind: subject_kind(kind) };
    let place = elea_library::Subject::new((width, height), cells);
    Box::new(FoundSubject(place.map(|place| elea_library::FoundSubject::new(subject, place))))
}

const fn opaque([red, green, blue]: [f32; 3]) -> [f32; 4] {
    [red, green, blue, 1.0]
}

fn picked(found: Option<Result<(), elea_library::Unpicked>>) -> ffi::Pick {
    match found {
        Some(Ok(())) => ffi::Pick::Done,
        Some(Err(elea_library::Unpicked::TooBright)) => ffi::Pick::TooBright,
        Some(Err(elea_library::Unpicked::TooDark)) => ffi::Pick::TooDark,
        Some(Err(elea_library::Unpicked::TooColourful)) => ffi::Pick::TooColourful,
        None => ffi::Pick::Beside,
    }
}

#[expect(clippy::cast_possible_truncation, reason = "sides of tables and maps, all small")]
fn texels(width: usize, texels: impl Iterator<Item = [f32; 4]>) -> ffi::Texels {
    let mut values: Vec<f32> = texels.flatten().collect();
    let height = (values.len() / 4).div_ceil(width);
    values.resize(width * height * 4, 0.0);
    ffi::Texels { width: width as u32, height: height as u32, values }
}

impl Darkroom {
    fn width(&self) -> u32 {
        self.0.picture().width
    }

    fn height(&self) -> u32 {
        self.0.picture().height
    }

    fn is_wide(&self) -> bool {
        self.0.space() == Space::DisplayP3
    }

    #[expect(clippy::cast_possible_truncation, reason = "a graphics card counts in f32")]
    fn luminance(&self) -> [f32; 3] {
        self.0.space().luminance().map(|part| part as f32)
    }

    fn lit(&self, light: &SensorLight) -> Box<Self> {
        Box::new(Self(self.0.lit(light.0.clone())))
    }

    fn lit_as(&self, other: &Self) -> Box<Self> {
        Box::new(Self(self.0.lit(other.0.light().cloned())))
    }

    fn learn_subject(&self, found: &FoundSubject) {
        if let Some(found) = &found.0 {
            found.teach(&self.0);
        }
    }

    fn knows_subject_of(&self, stage: &Stage) -> bool {
        Mask::subjects_of(stage.0.masks()).iter().all(|subject| self.0.knows_subject(&subject.map))
    }

    fn learn_subjects_of(&self, other: &Self) {
        self.0.learn_subjects_of(&other.0);
    }

    fn has_light(&self) -> bool {
        self.0.light().is_some()
    }

    fn codes(&self) -> &[u8] {
        self.0.codes().map_or(&[], |codes| &codes.pixels)
    }

    fn codes_width(&self) -> u32 {
        self.0.codes().map_or(0, |codes| codes.width)
    }

    fn codes_height(&self) -> u32 {
        self.0.codes().map_or(0, |codes| codes.height)
    }

    fn has_retouching_of(&self, light: &Light) -> bool {
        *self.0.retouching() == light.retouching
    }

    fn is_as(&self, light: &Light) -> bool {
        self.has_retouching_of(light) && self.0.amounts() == Amounts::from(&light.adjustments)
    }

    fn redone(&self, light: &Light) -> Box<Darkroom> {
        Box::new(Darkroom(self.0.redone(&light.retouching, Amounts::from(&light.adjustments))))
    }

    fn pixels(&self) -> &[u8] {
        &self.0.picture().pixels
    }

    fn healed(&self) -> &[u8] {
        &self.0.healed().pixels
    }

    fn light_map(&self) -> ffi::Texels {
        let map = self.0.map();
        texels(map.size().0, map.cells().iter().copied().map(opaque))
    }

    fn brightness_map(&self) -> ffi::Texels {
        let map = self.0.brightness();
        texels(map.size().0, map.cells().iter().map(|[slope, offset]| [*slope, *offset, 0.0, 1.0]))
    }

    fn tint_map(&self) -> ffi::Texels {
        let map = self.0.tints();
        texels(map.size().0, map.texels())
    }

    fn survey_detail(&self) {
        let _ = self.0.detail();
    }

    #[expect(clippy::cast_possible_truncation, reason = "sides of a map, all small")]
    fn detail_map(&self) -> ffi::DetailMap {
        let map = self.0.detail();
        let fine = map.fine();
        let ([red, green, blue], lost) = map.haze();
        ffi::DetailMap {
            areas: texels(map.size().0, map.cells().iter().copied()),
            fine: ffi::Image {
                width: fine.size.0 as u32,
                height: fine.size.1 as u32,
                pixels: fine.cells.iter().flat_map(|[texture, skin]| [*texture, *skin, 0, u8::MAX]).collect(),
            },
            haze: [red, green, blue, lost],
        }
    }

    fn histogram(&self, development: &Development) -> Vec<f32> {
        self.0.histogram(&development.0).concat()
    }

    fn drawn(&self, development: &Development) -> ffi::Image {
        image(self.0.drawn(&development.0))
    }

    fn close_up(&self, excerpt: &Excerpt, light: &Light, development: &Development) -> ffi::Image {
        let amounts = Amounts::from(&light.adjustments);
        let close_up = |excerpt| image(self.0.close_up(excerpt, &amounts, &development.0));
        excerpt.0.as_ref().map_or_else(empty_image, close_up)
    }
}

impl Ground {
    fn is_same(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Fitting {
    fn problem(&self) -> ffi::FittingProblem {
        fitting_problem(self.0.problem)
    }

    fn has_style(&self) -> bool {
        self.0.style.is_some()
    }
}

impl History {
    fn versions(&self) -> Vec<ffi::HistoryVersion> {
        let version = |version: &elea_library::Version| ffi::HistoryVersion {
            id: version.id,
            words: words(&version.words),
            author: version.author.clone().unwrap_or_default(),
            created_at: version.created_at,
            is_undone: version.undone,
            name: version.name.clone().unwrap_or_default(),
            steps: version.steps.iter().map(|(told, _)| words(told)).collect(),
        };
        self.0.iter().map(version).collect()
    }

    fn stage_of(&self, version: u32, step: i32) -> Box<Stage> {
        let stage = self.0.get(at(version)).and_then(|version| match usize::try_from(step) {
            Ok(step) => version.steps.get(step).map(|(_, stage)| stage),
            Err(_) => Some(&version.stage),
        });
        Box::new(Stage(stage.cloned().unwrap_or_else(elea_library::Stage::original)))
    }
}

impl Steps {
    fn words(&self) -> Vec<ffi::Words> {
        self.0.iter().map(|(told, _)| words(told)).collect()
    }

    fn stage(&self, index: u32) -> Box<Stage> {
        let stage = self.0.get(at(index)).map(|(_, stage)| stage.clone());
        Box::new(Stage(stage.unwrap_or_else(elea_library::Stage::original)))
    }
}

impl Stage {
    fn is_same(&self, other: &Self) -> bool {
        self.0.is_same(&other.0)
    }

    fn is_known(&self) -> bool {
        self.0.is_known
    }
}

fn history_of(entries: &str, width: u32, height: u32) -> Box<History> {
    Box::new(History(elea_library::history_of(entries, (width, height), Subjects::All)))
}

fn original_stage() -> Box<Stage> {
    Box::new(Stage(elea_library::Stage::original()))
}

fn at(index: u32) -> usize {
    usize::try_from(index).unwrap_or(usize::MAX)
}

fn words(words: &elea_library::Words) -> ffi::Words {
    ffi::Words {
        phrases: words.phrases.iter().map(phrase).collect(),
        more: u32::try_from(words.more).unwrap_or(u32::MAX),
    }
}

fn phrase(phrase: &elea_library::Phrase) -> ffi::Phrase {
    use elea_library::Phrase;
    let plain = |kind| ffi::Phrase {
        kind,
        text: String::new(),
        setting: ffi::LightSetting::Exposure,
        value: 100.0,
        across: 0.0,
        time: 0,
        is_exact: false,
        is_copied: false,
        mask: ffi::MaskKind::Brush,
        number: 0,
        shape: ffi::MaskKind::Brush,
        joining: ffi::MaskJoining::Add,
        improvement: ffi::Improvement::Bluer,
    };
    let of_mask = |kind, name: &MaskName| ffi::Phrase { mask: name.kind.into(), number: number(name), ..plain(kind) };
    let counted = |kind, count: usize| ffi::Phrase { number: u32::try_from(count).unwrap_or(u32::MAX), ..plain(kind) };
    match phrase {
        Phrase::Nothing => plain(ffi::PhraseKind::Nothing),
        Phrase::Unknown => plain(ffi::PhraseKind::Unknown),
        Phrase::Reset => plain(ffi::PhraseKind::Reset),
        Phrase::Undone => plain(ffi::PhraseKind::Undone),
        Phrase::TakenOver => plain(ffi::PhraseKind::TakenOver),
        Phrase::Copied => plain(ffi::PhraseKind::Copied),
        Phrase::CopiedStyle(style) => ffi::Phrase { is_copied: true, ..style_phrase(style, plain) },
        Phrase::Back(time) => ffi::Phrase { time: *time, ..plain(ffi::PhraseKind::Back) },
        Phrase::Mirrored => plain(ffi::PhraseKind::Mirrored),
        Phrase::Turned => plain(ffi::PhraseKind::Turned),
        Phrase::Straightened(degrees) => ffi::Phrase { value: *degrees, ..plain(ffi::PhraseKind::Straightened) },
        Phrase::StraightenedNot => plain(ffi::PhraseKind::StraightenedNot),
        Phrase::Perspective(tilt) => {
            ffi::Phrase { value: tilt.vertical, across: tilt.horizontal, ..plain(ffi::PhraseKind::Perspective) }
        }
        Phrase::PerspectiveNot => plain(ffi::PhraseKind::PerspectiveNot),
        Phrase::Cropped => plain(ffi::PhraseKind::Cropped),
        Phrase::CroppedTo(width, height) => {
            ffi::Phrase { text: format!("{width}:{height}"), ..plain(ffi::PhraseKind::CroppedTo) }
        }
        Phrase::CroppedNot => plain(ffi::PhraseKind::CroppedNot),
        Phrase::Style(style) => style_phrase(style, plain),
        Phrase::Preset(name) => ffi::Phrase { text: name.clone(), ..plain(ffi::PhraseKind::Preset) },
        Phrase::StyleRemoved => plain(ffi::PhraseKind::StyleRemoved),
        Phrase::Amount(setting, value) => {
            ffi::Phrase { setting: light_setting(*setting), value: *value, ..plain(ffi::PhraseKind::Amount) }
        }
        Phrase::Curve => plain(ffi::PhraseKind::Curve),
        Phrase::Ranges => plain(ffi::PhraseKind::Ranges),
        Phrase::Grading => plain(ffi::PhraseKind::Grading),
        Phrase::MaskAdded(name) => of_mask(ffi::PhraseKind::MaskAdded, name),
        Phrase::MaskRemoved(name) => of_mask(ffi::PhraseKind::MaskRemoved, name),
        Phrase::MaskAmount(name, setting, value) => ffi::Phrase {
            setting: light_setting(*setting),
            value: *value,
            ..of_mask(ffi::PhraseKind::MaskAmount, name)
        },
        Phrase::MaskChanged(name) => of_mask(ffi::PhraseKind::MaskChanged, name),
        Phrase::ShapeAdded(name, joining, kind) => ffi::Phrase {
            shape: (*kind).into(),
            joining: (*joining).into(),
            ..of_mask(ffi::PhraseKind::ShapeAdded, name)
        },
        Phrase::ShapeRemoved(name, kind) => {
            ffi::Phrase { shape: (*kind).into(), ..of_mask(ffi::PhraseKind::ShapeRemoved, name) }
        }
        Phrase::Improved(kind, improvement, strength) => ffi::Phrase {
            mask: (*kind).into(),
            improvement: (*improvement).into(),
            value: f64::from(*strength),
            ..plain(ffi::PhraseKind::Improved)
        },
        Phrase::ImprovementRemoved(kind, improvement) => ffi::Phrase {
            mask: (*kind).into(),
            improvement: (*improvement).into(),
            ..plain(ffi::PhraseKind::ImprovementRemoved)
        },
        Phrase::SpotsAdded(count) => counted(ffi::PhraseKind::SpotsAdded, *count),
        Phrase::SpotsRemoved(count) => counted(ffi::PhraseKind::SpotsRemoved, *count),
        Phrase::SpotChanged => plain(ffi::PhraseKind::SpotChanged),
        Phrase::EyesAdded(count) => counted(ffi::PhraseKind::EyesAdded, *count),
        Phrase::EyesRemoved(count) => counted(ffi::PhraseKind::EyesRemoved, *count),
        Phrase::EyeChanged => plain(ffi::PhraseKind::EyeChanged),
    }
}

fn style_phrase(style: &elea_library::StyleWords, plain: impl Fn(ffi::PhraseKind) -> ffi::Phrase) -> ffi::Phrase {
    let (kind, text) = match (&style.preset, &style.look) {
        (Some(name), _) => (ffi::PhraseKind::Preset, name.as_str()),
        (None, Some(title)) if style.is_imported => (ffi::PhraseKind::ImportedLook, title.as_str()),
        (None, Some(key)) => (ffi::PhraseKind::Look, key.as_str()),
        (None, None) if style.is_correction => (ffi::PhraseKind::Correction, ""),
        (None, None) => (ffi::PhraseKind::UnnamedPreset, ""),
    };
    ffi::Phrase { text: text.to_owned(), value: style.strength, is_exact: style.exact, ..plain(kind) }
}

/// The way back from [`of_index`], without the index.
fn light_setting(setting: elea_library::Setting) -> ffi::LightSetting {
    use elea_library::{ColorPart, Setting};
    match setting {
        Setting::Exposure => ffi::LightSetting::Exposure,
        Setting::Contrast => ffi::LightSetting::Contrast,
        Setting::Highlights => ffi::LightSetting::Highlights,
        Setting::Shadows => ffi::LightSetting::Shadows,
        Setting::Whites => ffi::LightSetting::Whites,
        Setting::Blacks => ffi::LightSetting::Blacks,
        Setting::EvenLight => ffi::LightSetting::EvenLight,
        Setting::Temperature => ffi::LightSetting::Temperature,
        Setting::Tint => ffi::LightSetting::Tint,
        Setting::Vibrance => ffi::LightSetting::Vibrance,
        Setting::Saturation => ffi::LightSetting::Saturation,
        Setting::Texture => ffi::LightSetting::Texture,
        Setting::Clarity => ffi::LightSetting::Clarity,
        Setting::Dehaze => ffi::LightSetting::Dehaze,
        Setting::Sharpness => ffi::LightSetting::Sharpness,
        Setting::SharpnessRadius => ffi::LightSetting::SharpnessRadius,
        Setting::SharpnessProtection => ffi::LightSetting::SharpnessProtection,
        Setting::Noise => ffi::LightSetting::Noise,
        Setting::ColorNoise => ffi::LightSetting::ColorNoise,
        Setting::Vignette => ffi::LightSetting::Vignette,
        Setting::VignetteMidpoint => ffi::LightSetting::VignetteMidpoint,
        Setting::VignetteFeather => ffi::LightSetting::VignetteFeather,
        Setting::VignetteRoundness => ffi::LightSetting::VignetteRoundness,
        Setting::Grain => ffi::LightSetting::Grain,
        Setting::GrainSize => ffi::LightSetting::GrainSize,
        Setting::GrainRoughness => ffi::LightSetting::GrainRoughness,
        Setting::Range(_, ColorPart::Hue) => ffi::LightSetting::RangeHue,
        Setting::Range(_, ColorPart::Saturation) => ffi::LightSetting::RangeSaturation,
        Setting::Range(_, ColorPart::Luminance) => ffi::LightSetting::RangeLuminance,
        Setting::Tone(_, ColorPart::Hue) => ffi::LightSetting::ToneHue,
        Setting::Tone(_, ColorPart::Saturation) => ffi::LightSetting::ToneSaturation,
        Setting::Tone(_, ColorPart::Luminance) => ffi::LightSetting::ToneLuminance,
        Setting::Balance => ffi::LightSetting::Balance,
        Setting::Blending => ffi::LightSetting::Blending,
    }
}

fn style_offer(offer: &elea_library::Offer) -> ffi::StyleOffer {
    use elea_library::Offer;
    let id = offer.id();
    let empty = |look: &str| ffi::StyleOffer {
        id: String::new(),
        look: look.to_owned(),
        name: String::new(),
        group: String::new(),
        notes: Vec::new(),
    };
    match offer {
        Offer::Correction => ffi::StyleOffer { id, ..empty("") },
        Offer::Look(key) => ffi::StyleOffer { id, ..empty(key) },
        Offer::Preset(preset) => ffi::StyleOffer {
            id,
            look: String::new(),
            name: preset.name.clone(),
            group: preset.group.clone().unwrap_or_default(),
            notes: preset.notes.iter().map(preset_note).collect(),
        },
    }
}

fn preset_note(note: &elea_library::PresetNote) -> ffi::PresetNote {
    use elea_library::PresetNoteKind as Kind;
    let kind = match note.kind {
        Kind::Profile => ffi::PresetNoteKind::Profile,
        Kind::LookTable => ffi::PresetNoteKind::LookTable,
        Kind::OldProcess => ffi::PresetNoteKind::OldProcess,
        Kind::WhiteBalance => ffi::PresetNoteKind::WhiteBalance,
        Kind::Automatic => ffi::PresetNoteKind::Automatic,
        Kind::Masks => ffi::PresetNoteKind::Masks,
        Kind::PointColor => ffi::PresetNoteKind::PointColor,
        Kind::Calibration => ffi::PresetNoteKind::Calibration,
        Kind::Texture => ffi::PresetNoteKind::Texture,
        Kind::Clarity => ffi::PresetNoteKind::Clarity,
        Kind::Dehaze => ffi::PresetNoteKind::Dehaze,
        Kind::Sharpening => ffi::PresetNoteKind::Sharpening,
        Kind::NoiseReduction => ffi::PresetNoteKind::NoiseReduction,
        Kind::Grain => ffi::PresetNoteKind::Grain,
        Kind::Vignette => ffi::PresetNoteKind::Vignette,
        Kind::LensCorrection => ffi::PresetNoteKind::LensCorrection,
        Kind::LensBlur => ffi::PresetNoteKind::LensBlur,
        Kind::Transform => ffi::PresetNoteKind::Transform,
        Kind::Crop => ffi::PresetNoteKind::Crop,
        Kind::Hdr => ffi::PresetNoteKind::Hdr,
        Kind::ParametricCurve => ffi::PresetNoteKind::ParametricCurve,
        Kind::Other => ffi::PresetNoteKind::Other,
    };
    ffi::PresetNote { kind, detail: note.detail.clone().unwrap_or_default() }
}

fn new_excerpt(
    pixels: &[u8],
    width: u32,
    height: u32,
    wide: bool,
    light: &Light,
    part: ffi::PhotoPart,
) -> Box<Excerpt> {
    let ffi::PhotoPart { left, top, right, bottom } = part;
    let part = elea_library::Area { left, top, right, bottom };
    Box::new(Excerpt(elea_library::Excerpt::new(pixels, (width, height), &light.retouching, part, space(wide))))
}

impl Colour {
    fn is_all_known(&self) -> bool {
        self.0.is_all_known()
    }
}

impl Light {
    fn is_neutral(&self) -> bool {
        self.adjustments.is_neutral()
    }

    fn without_retouching(&self) -> Box<Self> {
        let Self { base, ref adjustments, ref masks, .. } = *self;
        let (adjustments, masks) = (adjustments.clone(), masks.clone());
        Box::new(Self { base, adjustments, masks, retouching: Retouching::default() })
    }

    fn develops_as(&self, other: &Self) -> bool {
        let grain = self.adjustments.grain;
        self.base == other.base
            && self.masks == other.masks
            && self.retouching == other.retouching
            && self.adjustments == elea_library::Adjustments { grain, ..other.adjustments.clone() }
    }

    fn colours_as(&self, other: &Self) -> bool {
        let elea_library::Adjustments { sharpness, noise, color_noise, .. } = self.adjustments;
        let adjustments = elea_library::Adjustments { sharpness, noise, color_noise, ..other.adjustments.clone() };
        let (masks, retouching) = (other.masks.clone(), other.retouching.clone());
        let other = Self { base: other.base, adjustments, masks, retouching };
        self.develops_as(&other)
    }
}

#[expect(clippy::cast_possible_truncation, reason = "a graphics card counts in f32, and a table is small")]
impl Development {
    fn is_complete(&self) -> bool {
        self.0.complete
    }

    fn even_light(&self) -> f32 {
        self.0.even_light() as f32
    }

    fn detail(&self) -> [f32; 3] {
        self.0.detail().map(|amount| amount as f32)
    }

    fn exposure(&self) -> f32 {
        self.0.exposure() as f32
    }

    fn table_size(&self) -> u32 {
        self.0.lut().size() as u32
    }

    fn tables(&self) -> ffi::Texels {
        tables(self.luts())
    }

    fn has_tables_of(&self, other: &Self) -> bool {
        self.luts().map(ptr::from_ref).eq(other.luts().map(ptr::from_ref))
    }

    fn is_lit(&self) -> bool {
        self.0.is_lit()
    }

    fn relights(&self) -> ffi::Texels {
        tables(self.relights_of_all().flatten())
    }

    fn relight_size(&self) -> u32 {
        self.relights_of_all().flatten().next().map_or(0, |lut| lut.size() as u32)
    }

    fn relight_places(&self) -> Vec<f32> {
        let mut places = (1..=u8::MAX).map(f32::from);
        self.relights_of_all().map(|relight| relight.and_then(|_| places.next()).unwrap_or_default()).collect()
    }

    fn needs_detail(&self) -> bool {
        self.0.needs().detail
    }

    fn needs_brightness(&self) -> bool {
        self.0.needs().brightness
    }

    fn needs_tints(&self) -> bool {
        self.0.needs().tints
    }
}

impl Development {
    fn luts(&self) -> impl Iterator<Item = &Lut> {
        iter::once(self.0.lut()).chain(self.0.masks().iter().map(MaskLayer::lut))
    }

    fn relights_of_all(&self) -> impl Iterator<Item = Option<&Lut>> {
        iter::once(self.0.relight()).chain(self.0.masks().iter().map(MaskLayer::relight))
    }
}

/// Each its shaper and then its samples.
#[expect(clippy::cast_possible_truncation, reason = "a graphics card counts in f32")]
fn tables<'a>(luts: impl Iterator<Item = &'a Lut>) -> ffi::Texels {
    let table = |lut: &'a Lut| {
        let shaper = lut.shaper().iter().map(|place| [*place as f32; 3]);
        shaper.chain(lut.values().iter().copied()).map(opaque)
    };
    texels(TABLE_ROW, luts.flat_map(table))
}

impl From<ffi::CropRatio> for elea_library::Ratio {
    fn from(ratio: ffi::CropRatio) -> Self {
        match ratio {
            ffi::CropRatio::Original => Self::Original,
            ffi::CropRatio::Square => Self::Square,
            ffi::CropRatio::FourToThree => Self::FourToThree,
            ffi::CropRatio::ThreeToTwo => Self::ThreeToTwo,
            ffi::CropRatio::SixteenToNine => Self::SixteenToNine,
            _ => Self::Free,
        }
    }
}

impl From<elea_library::AssetRow> for ffi::AssetRow {
    fn from(row: elea_library::AssetRow) -> Self {
        Self {
            key: row.key,
            local_time: row.local_time,
            placed_time: row.placed_time,
            ratio: row.ratio,
            color: row.color,
            flags: row.flags,
            duration_ms: row.duration_ms,
            version: row.version,
            stack: row.stack,
        }
    }
}

impl From<elea_library::PersonSummary> for ffi::PersonSummary {
    fn from(person: elea_library::PersonSummary) -> Self {
        Self {
            id: person.id,
            name: person.name,
            favorite: person.favorite,
            hidden: person.hidden,
            shared: person.shared,
            count: person.count,
            cover: person.cover.unwrap_or_default(),
        }
    }
}

impl From<&ffi::FaceChoice> for elea_library::FaceChoice {
    fn from(choice: &ffi::FaceChoice) -> Self {
        if choice.faces.is_empty() {
            Self::Photos { person: choice.person.clone(), keys: choice.keys.clone() }
        } else {
            Self::Faces(choice.faces.clone())
        }
    }
}

impl From<&ffi::FacePlace> for elea_library::FacePlace {
    fn from(&ffi::FacePlace { left, top, width, height }: &ffi::FacePlace) -> Self {
        Self { left, top, width, height }
    }
}

impl From<elea_library::AlbumMember> for ffi::AlbumMember {
    fn from(member: elea_library::AlbumMember) -> Self {
        Self { id: member.id, name: member.name, is_user: member.is_user, can_add: member.can_add, count: member.count }
    }
}

impl From<elea_library::AlbumLink> for ffi::AlbumLink {
    fn from(link: elea_library::AlbumLink) -> Self {
        Self {
            id: link.id,
            label: link.label.unwrap_or_default(),
            created_at: link.created_at,
            expires: link.expires_at.is_some(),
            expires_at: link.expires_at.unwrap_or_default(),
            has_password: link.has_password,
            allows_downloads: link.allows_downloads,
            gives_originals: link.gives_originals,
            access: match link.access {
                elea_library::LinkAccess::View => ffi::LinkAccess::View,
                elea_library::LinkAccess::ViewAndAdd => ffi::LinkAccess::ViewAndAdd,
                elea_library::LinkAccess::Add => ffi::LinkAccess::Add,
            },
        }
    }
}

impl From<ffi::NewAlbumLink> for elea_library::NewAlbumLink {
    fn from(link: ffi::NewAlbumLink) -> Self {
        let given = |text: String| (!text.is_empty()).then_some(text);
        Self {
            label: given(link.label),
            expires_at: link.expires.then_some(link.expires_at),
            password: given(link.password),
            allows_downloads: link.allows_downloads,
            gives_originals: link.gives_originals,
            accepts_future_photos: link.accepts_future_photos,
            access: link_access(link.access),
        }
    }
}

impl From<ffi::AlbumLinkChange> for elea_library::AlbumLinkChange {
    fn from(change: ffi::AlbumLinkChange) -> Self {
        fn becomes<T>(changes: bool, value: Option<T>) -> FieldChange<T> {
            if changes { value.map_or(FieldChange::Remove, FieldChange::Set) } else { FieldChange::Keep }
        }
        let given = |text: String| (!text.is_empty()).then_some(text);
        Self {
            label: becomes(change.changes_label, given(change.label)),
            expires_at: becomes(change.changes_expiry, change.expires.then_some(change.expires_at)),
            password: becomes(change.changes_password, given(change.password)),
            allows_downloads: change.changes_downloads.then_some(change.allows_downloads),
            gives_originals: change.changes_originals.then_some(change.gives_originals),
            access: change.changes_access.then(|| link_access(change.access)),
        }
    }
}

fn link_access(access: ffi::LinkAccess) -> elea_library::LinkAccess {
    match access {
        ffi::LinkAccess::ViewAndAdd => elea_library::LinkAccess::ViewAndAdd,
        ffi::LinkAccess::Add => elea_library::LinkAccess::Add,
        _ => elea_library::LinkAccess::View,
    }
}

impl From<elea_library::Invitation> for ffi::Invitation {
    fn from(invitation: elea_library::Invitation) -> Self {
        Self {
            id: invitation.id,
            user: invitation.user,
            invited_by: invitation.invited_by,
            created_at: invitation.created_at,
        }
    }
}

impl From<elea_library::SharingRule> for ffi::SharingRule {
    fn from(rule: elea_library::SharingRule) -> Self {
        Self {
            has_start: rule.start_day.is_some(),
            start_day: rule.start_day.unwrap_or_default(),
            camera_only: rule.camera_only,
        }
    }
}

impl From<ffi::SharingRule> for elea_library::SharingRule {
    fn from(rule: ffi::SharingRule) -> Self {
        Self { start_day: rule.has_start.then_some(rule.start_day), camera_only: rule.camera_only }
    }
}

impl TryFrom<&ffi::Scope> for elea_library::Scope {
    type Error = elea_library::Error;

    fn try_from(scope: &ffi::Scope) -> elea_library::Result<Self> {
        Ok(match scope.kind {
            ffi::ScopeKind::Favorites => Self::Favorites,
            ffi::ScopeKind::Collection => {
                Self::Collection(elea_library::collection_with(&scope.id).ok_or(elea_library::Error::Unsupported)?)
            }
            ffi::ScopeKind::Archive => Self::Archive,
            ffi::ScopeKind::Trash => Self::Trash,
            ffi::ScopeKind::Album => Self::Album(scope.id.clone()),
            ffi::ScopeKind::Person => Self::Person(scope.id.clone()),
            ffi::ScopeKind::Place => Self::Place(scope.id.clone()),
            ffi::ScopeKind::Trip => Self::Trip(scope.id.clone()),
            ffi::ScopeKind::Memory => Self::Memory(scope.id.clone()),
            ffi::ScopeKind::Search => Self::Search(scope.id.clone()),
            ffi::ScopeKind::Notice => Self::Notice(scope.id.clone()),
            ffi::ScopeKind::Hidden => Self::Hidden,
            ffi::ScopeKind::Guests => Self::Guests(guest_filter(scope.id == "refused")),
            _ => Self::Library,
        })
    }
}

fn guest_filter(refused: bool) -> elea_library::GuestFileFilter {
    if refused { elea_library::GuestFileFilter::Refused } else { elea_library::GuestFileFilter::Waiting }
}

fn guest_batch(batch: elea_library::GuestBatch) -> ffi::GuestBatch {
    ffi::GuestBatch {
        id: batch.id,
        guest: batch.guest,
        sent_at: batch.sent_at,
        has_album: batch.album.is_some(),
        album: batch.album.unwrap_or_default(),
        link: batch.link.unwrap_or_default(),
    }
}

fn guest_file(file: elea_library::GuestFile) -> ffi::GuestFile {
    ffi::GuestFile {
        key: file.key,
        id: file.id,
        batch: file.batch,
        state: match file.state {
            elea_library::GuestFileState::Checking => ffi::GuestFileState::Checking,
            elea_library::GuestFileState::Ready => ffi::GuestFileState::Ready,
            elea_library::GuestFileState::Unreadable => ffi::GuestFileState::Unreadable,
        },
        is_video: file.is_video,
        duration_ms: file.duration_ms.unwrap_or_default(),
        deleted_at: file.deleted_at,
        duplicate: match file.duplicate {
            None => ffi::GuestDuplicate::None,
            Some(elea_library::GuestDuplicate { exact: true, trashed: false, .. }) => ffi::GuestDuplicate::Same,
            Some(elea_library::GuestDuplicate { exact: false, trashed: false, .. }) => ffi::GuestDuplicate::Similar,
            Some(elea_library::GuestDuplicate { exact: true, trashed: true, .. }) => ffi::GuestDuplicate::SameInTrash,
            Some(elea_library::GuestDuplicate { exact: false, trashed: true, .. }) => {
                ffi::GuestDuplicate::SimilarInTrash
            }
        },
    }
}

impl TryFrom<&ffi::Pin> for elea_library::Pin {
    type Error = elea_library::Error;

    fn try_from(pin: &ffi::Pin) -> elea_library::Result<Self> {
        Ok(match pin.kind {
            ffi::PinKind::Favorites => Self::Favorites,
            ffi::PinKind::Places => Self::Places,
            ffi::PinKind::Collection => {
                Self::Collection(elea_library::collection_with(&pin.id).ok_or(elea_library::Error::Unsupported)?)
            }
            ffi::PinKind::Album => Self::Album(pin.id.clone()),
            ffi::PinKind::Person => Self::Person(pin.id.clone()),
            ffi::PinKind::Place => Self::Place(pin.id.clone()),
            ffi::PinKind::Trip => Self::Trip(pin.id.clone()),
            // cxx lets the other side make up a value.
            _ => return Err(elea_library::Error::Unsupported),
        })
    }
}

impl From<elea_library::Pin> for ffi::Pin {
    fn from(pin: elea_library::Pin) -> Self {
        let (kind, id) = match pin {
            elea_library::Pin::Favorites => (ffi::PinKind::Favorites, String::new()),
            elea_library::Pin::Places => (ffi::PinKind::Places, String::new()),
            elea_library::Pin::Collection(collection) => {
                (ffi::PinKind::Collection, elea_library::collection_key(collection))
            }
            elea_library::Pin::Album(id) => (ffi::PinKind::Album, id),
            elea_library::Pin::Person(id) => (ffi::PinKind::Person, id),
            elea_library::Pin::Place(city) => (ffi::PinKind::Place, city),
            elea_library::Pin::Trip(id) => (ffi::PinKind::Trip, id),
        };
        Self { kind, id }
    }
}

fn search_id(search: &ffi::PhotoSearch) -> String {
    let filters = SearchFilters {
        collection: elea_library::collection_with(&search.collection),
        rating: (search.stars > 0 && !search.unrated).then_some(search.stars),
        unrated: search.unrated,
        keywords: search.keywords.clone(),
        keywords_match: if search.any_keyword { KeywordsMatch::Any } else { KeywordsMatch::All },
        ..SearchFilters::default()
    };
    elea_library::PhotoSearch { text: search.text.clone(), filters }.id()
}

fn search_with(id: &str) -> ffi::PhotoSearch {
    let elea_library::PhotoSearch { text, filters } = elea_library::PhotoSearch::with_id(id);
    ffi::PhotoSearch {
        text,
        collection: filters.collection.map(elea_library::collection_key).unwrap_or_default(),
        stars: filters.rating.unwrap_or_default(),
        unrated: filters.unrated,
        keywords: filters.keywords,
        any_keyword: filters.keywords_match == KeywordsMatch::Any,
    }
}

fn account(account: Option<elea_library::Account>) -> ffi::Account {
    match account {
        Some(account) => ffi::Account {
            signed_in: true,
            draws_perspective: account.draws_perspective(),
            draws_masks: account.draws_masks(),
            draws_mask_colours: account.draws_mask_colours(),
            draws_mask_shapes: account.draws_mask_shapes(),
            draws_spots: account.draws_spots(),
            draws_eyes: account.draws_eyes(),
            keeps_versions: account.keeps_versions(),
            trims_videos: account.trims_videos(),
            filters_labels: account.filters_labels(),
            chooses_link_files: account.chooses_link_files(),
            makes_copies: account.makes_copies(),
            copies_versions: account.copies_versions(),
            finds_subjects: account.finds_subjects(),
            finds_sky: account.finds_sky(),
            finds_persons: account.finds_persons(),
            misses_subjects: account.misses_subjects(),
            misses_sky: account.misses_sky(),
            misses_persons: account.misses_persons(),
            kind: match account.kind {
                elea_library::ServerKind::Immich => ffi::ServerKind::Immich,
                elea_library::ServerKind::Elea => ffi::ServerKind::Elea,
            },
            server: account.server,
            user_name: account.user_name,
            login: account.login,
            read_only: account.read_only,
            avatar_color: account.avatar_color,
            picture: account.picture.unwrap_or_default(),
            keeps_trash: account.keeps_trash,
            editing: account.editing,
            expired: account.expired,
        },
        None => ffi::Account {
            signed_in: false,
            kind: ffi::ServerKind::Immich,
            server: String::new(),
            user_name: String::new(),
            login: String::new(),
            read_only: false,
            avatar_color: String::new(),
            picture: String::new(),
            keeps_trash: false,
            editing: 0,
            draws_perspective: false,
            draws_masks: false,
            draws_mask_colours: false,
            draws_mask_shapes: false,
            draws_spots: false,
            draws_eyes: false,
            keeps_versions: false,
            trims_videos: false,
            filters_labels: false,
            chooses_link_files: false,
            makes_copies: false,
            copies_versions: false,
            finds_subjects: false,
            finds_sky: false,
            finds_persons: false,
            misses_subjects: false,
            misses_sky: false,
            misses_persons: false,
            expired: false,
        },
    }
}

/// City and region by their German names if there are any, else by `names`; empty where unknown.
fn in_language(german: Option<elea_library::PlaceNames>, names: (Option<String>, Option<String>)) -> (String, String) {
    let (city, region) = german.map_or(names, |german| (Some(german.city), german.region));
    (city.unwrap_or_default(), region.unwrap_or_default())
}

fn details(details: elea_library::Details, german: bool) -> ffi::Details {
    let suggestions = details.suggestions.into_iter().map(|suggestion| ffi::FaceSuggestion {
        face: suggestion.face,
        person: suggestion.person,
        name: suggestion.name,
    });
    let (original_time, original_location) = (details.original_time, details.original_location);
    let drawn = details.drawn;
    let original_position = original_location.flatten();
    let german_place = details.german_place.filter(|_| german);
    let details = details.asset;
    let (city, state) = in_language(german_place, (details.city, details.state));
    ffi::Details {
        file_name: details.file_name,
        mime_type: details.mime_type.unwrap_or_default(),
        width: details.width.unwrap_or_default(),
        height: details.height.unwrap_or_default(),
        file_size: details.file_size.unwrap_or_default(),
        description: details.description.unwrap_or_default(),
        camera_make: details.camera_make.unwrap_or_default(),
        camera_model: details.camera_model.unwrap_or_default(),
        lens_model: details.lens_model.unwrap_or_default(),
        f_number: details.f_number.unwrap_or_default(),
        exposure_time: details.exposure_time.unwrap_or_default(),
        iso: details.iso.unwrap_or_default(),
        focal_length: details.focal_length.unwrap_or_default(),
        city,
        state,
        country: details.country.unwrap_or_default(),
        country_code: details.country_code.unwrap_or_default(),
        has_location: details.location.is_some(),
        latitude: details.location.map_or(0.0, |location| location.latitude),
        longitude: details.location.map_or(0.0, |location| location.longitude),
        people: details.people.into_iter().map(|person| ffi::PersonRef { id: person.id, name: person.name }).collect(),
        suggestions: suggestions.collect(),
        drawn,
        time_corrected: original_time.is_some(),
        has_original_time: original_time.flatten().is_some(),
        original_time: original_time.flatten().map(Into::into).unwrap_or_default(),
        location_corrected: original_location.is_some(),
        has_original_location: original_position.is_some(),
        original_latitude: original_position.map_or(0.0, |location| location.latitude),
        original_longitude: original_position.map_or(0.0, |location| location.longitude),
    }
}

fn capture_times(times: elea_library::Result<elea_library::CaptureTimes>) -> ffi::CaptureTimes {
    let (error, message, times) = match times {
        Ok(times) => (ffi::ErrorKind::None, String::new(), Some(times)),
        Err(error) => (error_kind(error.kind()), error.to_string(), None),
    };
    let moment = |moment: Option<elea_library::Moment>| moment.map(Into::into).unwrap_or_default();
    let offset = times.as_ref().and_then(|times| times.offset);
    let original = times.as_ref().and_then(|times| times.original);
    ffi::CaptureTimes {
        error,
        message,
        first: moment(times.as_ref().and_then(|times| times.first)),
        last: moment(times.as_ref().and_then(|times| times.last)),
        dated: times.map(|times| times.dated).unwrap_or_default(),
        has_offset: offset.is_some(),
        offset: offset.unwrap_or_default(),
        corrected: original.is_some(),
        has_original: original.flatten().is_some(),
        original: moment(original.flatten()),
    }
}

fn corrected(corrected: elea_library::Result<elea_library::Corrected>) -> ffi::Corrected {
    let (commands, count, left_out, error) = match corrected {
        Ok(corrected) => (corrected.commands, corrected.count, corrected.left_out, corrected.failed),
        Err(error) => (Vec::new(), 0, 0, Some(error)),
    };
    ffi::Corrected {
        error: error.as_ref().map_or(ffi::ErrorKind::None, |error| error_kind(error.kind())),
        message: error.map(|error| error.to_string()).unwrap_or_default(),
        commands,
        count: u32::try_from(count).unwrap_or(u32::MAX),
        left_out: u32::try_from(left_out).unwrap_or(u32::MAX),
    }
}

impl From<elea_library::Moment> for ffi::Moment {
    fn from(moment: elea_library::Moment) -> Self {
        Self {
            local: moment.local,
            nanos: moment.nanos,
            has_offset: moment.offset.is_some(),
            offset: moment.offset.unwrap_or_default(),
        }
    }
}

impl TryFrom<&ffi::Correction> for elea_library::Correction {
    type Error = elea_library::Error;

    fn try_from(correction: &ffi::Correction) -> elea_library::Result<Self> {
        let ffi::Moment { local, nanos, has_offset, offset } = correction.moment;
        Ok(match correction.kind {
            ffi::CorrectionKind::Time => {
                Self::Time(elea_library::Moment { local, nanos, offset: has_offset.then_some(offset) })
            }
            ffi::CorrectionKind::Shift => Self::Shift(correction.seconds),
            ffi::CorrectionKind::Offset => {
                Self::Offset(i32::try_from(correction.seconds).map_err(|_| elea_library::Error::InvalidMoment)?)
            }
            ffi::CorrectionKind::OriginalTime => Self::OriginalTime,
            ffi::CorrectionKind::Location => Self::Location(elea_library::Location {
                latitude: correction.latitude,
                longitude: correction.longitude,
            }),
            ffi::CorrectionKind::NoLocation => Self::NoLocation,
            ffi::CorrectionKind::OriginalLocation => Self::OriginalLocation,
            // cxx enums are open; every value the app builds is above.
            _ => return Err(elea_library::Error::Unsupported),
        })
    }
}

fn people_edit(undo: elea_library::Result<elea_library::PeopleUndo>) -> ffi::PeopleEdit {
    match undo {
        Ok(undo) => ffi::PeopleEdit { error: ffi::ErrorKind::None, message: String::new(), undo },
        Err(error) => {
            ffi::PeopleEdit { error: error_kind(error.kind()), message: error.to_string(), undo: String::new() }
        }
    }
}

fn fitting_problem(problem: Option<elea_library::FittingProblem>) -> ffi::FittingProblem {
    match problem {
        None => ffi::FittingProblem::None,
        Some(elea_library::FittingProblem::Offline) => ffi::FittingProblem::Offline,
        Some(elea_library::FittingProblem::NotReady) => ffi::FittingProblem::NotReady,
        Some(elea_library::FittingProblem::Failed) => ffi::FittingProblem::Failed,
    }
}

fn photos_edited(edited: elea_library::Result<elea_library::Edited>) -> ffi::PhotosEdited {
    let (error, message, edited) = match edited {
        Ok(edited) => (ffi::ErrorKind::None, String::new(), edited),
        Err(error) => (error_kind(error.kind()), error.to_string(), elea_library::Edited::default()),
    };
    ffi::PhotosEdited { error, message, count: u32::try_from(edited.count).unwrap_or(u32::MAX), undo: edited.undo }
}

fn album_created(created: elea_library::Result<String>) -> ffi::AlbumCreated {
    match created {
        Ok(id) => ffi::AlbumCreated { error: ffi::ErrorKind::None, message: String::new(), id },
        Err(error) => {
            ffi::AlbumCreated { error: error_kind(error.kind()), message: error.to_string(), id: String::new() }
        }
    }
}

fn album_changed(changed: elea_library::Result<elea_library::AlbumChanged>) -> ffi::AlbumChanged {
    let (error, message, changed) = match changed {
        Ok(changed) => (ffi::ErrorKind::None, String::new(), changed),
        Err(error) => (error_kind(error.kind()), error.to_string(), elea_library::AlbumChanged::default()),
    };
    ffi::AlbumChanged { error, message, count: u32::try_from(changed.count).unwrap_or(u32::MAX), undo: changed.undo }
}

fn sign_in_result(result: elea_library::Result<elea_library::Account>) -> ffi::SignInResult {
    match result {
        Ok(account) => ffi::SignInResult {
            error: ffi::ErrorKind::None,
            message: String::new(),
            account: self::account(Some(account)),
        },
        Err(error) => ffi::SignInResult {
            error: error_kind(error.kind()),
            message: error.to_string(),
            account: self::account(None),
        },
    }
}

fn album_role(role: elea_library::AlbumRole) -> ffi::AlbumRole {
    match role {
        elea_library::AlbumRole::Owner => ffi::AlbumRole::Owner,
        elea_library::AlbumRole::Contributor => ffi::AlbumRole::Contributor,
        elea_library::AlbumRole::Viewer => ffi::AlbumRole::Viewer,
    }
}

fn alert(alert: elea_library::Alert) -> ffi::Alert {
    use elea_library::AlertSubject as Subject;
    let mut shown = ffi::Alert {
        id: alert.id,
        created_at: alert.created_at,
        seen: alert.seen,
        kind: ffi::AlertKind::Space,
        shortage: ffi::Shortage::Low,
        disk: ffi::Disk::Originals,
        damaged: 0,
        device_id: String::new(),
        device: String::new(),
        last_seen_at: 0,
    };
    match alert.about {
        Subject::Space { shortage, disk } => {
            shown.shortage = match shortage {
                elea_library::Shortage::Low => ffi::Shortage::Low,
                elea_library::Shortage::DerivedWaits => ffi::Shortage::DerivedWaits,
                elea_library::Shortage::Full => ffi::Shortage::Full,
            };
            shown.disk = match disk {
                elea_library::Disk::Originals => ffi::Disk::Originals,
                elea_library::Disk::Database => ffi::Disk::Database,
                elea_library::Disk::Previews => ffi::Disk::Previews,
            };
        }
        Subject::OriginalsAway => shown.kind = ffi::AlertKind::OriginalsAway,
        Subject::SnapshotFailed => shown.kind = ffi::AlertKind::SnapshotFailed,
        Subject::SnapshotOverdue => shown.kind = ffi::AlertKind::SnapshotOverdue,
        Subject::Damage { originals } => {
            shown.kind = ffi::AlertKind::Damage;
            shown.damaged = originals;
        }
        Subject::SilentDevice { device_id, name, last_seen_at } => {
            shown.kind = ffi::AlertKind::SilentDevice;
            shown.device_id = device_id;
            shown.device = name;
            shown.last_seen_at = last_seen_at;
        }
    }
    shown
}

/// The other side has no optional strings; an empty one stands for none.
fn named(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

fn people_result(people: elea_library::Result<Vec<elea_library::Person>>) -> ffi::PeopleResult {
    match people {
        Ok(people) => ffi::PeopleResult {
            error: ffi::ErrorKind::None,
            message: String::new(),
            people: people.into_iter().map(|person| ffi::Person { id: person.id, name: person.name }).collect(),
        },
        Err(error) => {
            ffi::PeopleResult { error: error_kind(error.kind()), message: error.to_string(), people: Vec::new() }
        }
    }
}

fn keyword(text: &str) -> ffi::Keyword {
    let (name, key) =
        elea_library::Keyword::new(text).map_or_else(Default::default, |keyword| (keyword.name, keyword.key));
    ffi::Keyword { name, key }
}

fn outcome(result: elea_library::Result<()>) -> ffi::Outcome {
    match result {
        Ok(()) => ffi::Outcome { error: ffi::ErrorKind::None, message: String::new() },
        Err(error) => ffi::Outcome { error: error_kind(error.kind()), message: error.to_string() },
    }
}

fn error_kind(kind: elea_library::ErrorKind) -> ffi::ErrorKind {
    match kind {
        elea_library::ErrorKind::Offline => ffi::ErrorKind::Offline,
        elea_library::ErrorKind::InvalidAddress => ffi::ErrorKind::InvalidAddress,
        elea_library::ErrorKind::Unauthorized => ffi::ErrorKind::Unauthorized,
        elea_library::ErrorKind::SignedOut => ffi::ErrorKind::SignedOut,
        elea_library::ErrorKind::UnsupportedServer => ffi::ErrorKind::UnsupportedServer,
        elea_library::ErrorKind::ReadOnly => ffi::ErrorKind::ReadOnly,
        elea_library::ErrorKind::Keyring => ffi::ErrorKind::Keyring,
        elea_library::ErrorKind::InvalidCredentials => ffi::ErrorKind::InvalidCredentials,
        elea_library::ErrorKind::WrongPassword => ffi::ErrorKind::WrongPassword,
        elea_library::ErrorKind::HiddenClosed => ffi::ErrorKind::HiddenClosed,
        elea_library::ErrorKind::TooManyAttempts => ffi::ErrorKind::TooManyAttempts,
        elea_library::ErrorKind::Tls => ffi::ErrorKind::Tls,
        elea_library::ErrorKind::AnotherServer => ffi::ErrorKind::AnotherServer,
        elea_library::ErrorKind::AssetsGone => ffi::ErrorKind::AssetsGone,
        elea_library::ErrorKind::AssetTrashed => ffi::ErrorKind::AssetTrashed,
        elea_library::ErrorKind::NotStacked => ffi::ErrorKind::NotStacked,
        elea_library::ErrorKind::NotContributor => ffi::ErrorKind::NotContributor,
        elea_library::ErrorKind::Unmovable => ffi::ErrorKind::Unmovable,
        elea_library::ErrorKind::NotMember => ffi::ErrorKind::NotMember,
        elea_library::ErrorKind::SharedLibraryExists => ffi::ErrorKind::SharedLibraryExists,
        elea_library::ErrorKind::AlreadyMember => ffi::ErrorKind::AlreadyMember,
        elea_library::ErrorKind::AlreadyInvited => ffi::ErrorKind::AlreadyInvited,
        elea_library::ErrorKind::UnknownUser => ffi::ErrorKind::UnknownUser,
        elea_library::ErrorKind::InvitationGone => ffi::ErrorKind::InvitationGone,
        elea_library::ErrorKind::PersonGone => ffi::ErrorKind::PersonGone,
        elea_library::ErrorKind::FacesGone => ffi::ErrorKind::FacesGone,
        elea_library::ErrorKind::AnotherLibrary => ffi::ErrorKind::AnotherLibrary,
        elea_library::ErrorKind::UndoGone => ffi::ErrorKind::UndoGone,
        elea_library::ErrorKind::PictureChanged => ffi::ErrorKind::PictureChanged,
        elea_library::ErrorKind::EditOutdated => ffi::ErrorKind::EditOutdated,
        elea_library::ErrorKind::PlaceTaken => ffi::ErrorKind::PlaceTaken,
        elea_library::ErrorKind::TooManyFaces => ffi::ErrorKind::TooManyFaces,
        elea_library::ErrorKind::FaceNotDrawn => ffi::ErrorKind::FaceNotDrawn,
        elea_library::ErrorKind::NotAPhoto => ffi::ErrorKind::NotAPhoto,
        elea_library::ErrorKind::LaterEdit => ffi::ErrorKind::LaterEdit,
        elea_library::ErrorKind::InvalidEdit => ffi::ErrorKind::InvalidEdit,
        elea_library::ErrorKind::NotAVideo => ffi::ErrorKind::NotAVideo,
        elea_library::ErrorKind::InvalidTrim => ffi::ErrorKind::InvalidTrim,
        elea_library::ErrorKind::RenditionUnavailable => ffi::ErrorKind::RenditionUnavailable,
        elea_library::ErrorKind::SubjectNotKept => ffi::ErrorKind::SubjectNotKept,
        elea_library::ErrorKind::SubjectGone => ffi::ErrorKind::SubjectGone,
        elea_library::ErrorKind::SubjectsDisabled => ffi::ErrorKind::SubjectsDisabled,
        elea_library::ErrorKind::SubjectsNotReady => ffi::ErrorKind::SubjectsNotReady,
        elea_library::ErrorKind::TooManySubjects => ffi::ErrorKind::TooManySubjects,
        elea_library::ErrorKind::ServerMemoryLow => ffi::ErrorKind::ServerMemoryLow,
        elea_library::ErrorKind::SubjectFailed => ffi::ErrorKind::SubjectFailed,
        elea_library::ErrorKind::OriginalsAway => ffi::ErrorKind::OriginalsAway,
        elea_library::ErrorKind::TooManyPresets => ffi::ErrorKind::TooManyPresets,
        elea_library::ErrorKind::TooManyPins => ffi::ErrorKind::TooManyPins,
        elea_library::ErrorKind::ImplausibleTime => ffi::ErrorKind::ImplausibleTime,
        elea_library::ErrorKind::NoCaptureTime => ffi::ErrorKind::NoCaptureTime,
        elea_library::ErrorKind::Unsupported => ffi::ErrorKind::Unsupported,
        elea_library::ErrorKind::Cancelled => ffi::ErrorKind::Cancelled,
        elea_library::ErrorKind::TimedOut => ffi::ErrorKind::TimedOut,
        elea_library::ErrorKind::SearchDisabled
        | elea_library::ErrorKind::SearchNotReady
        | elea_library::ErrorKind::SearchUnavailable => ffi::ErrorKind::SearchUnavailable,
        elea_library::ErrorKind::AlbumGone => ffi::ErrorKind::AlbumGone,
        elea_library::ErrorKind::TripGone => ffi::ErrorKind::TripGone,
        elea_library::ErrorKind::AlbumForbidden => ffi::ErrorKind::AlbumForbidden,
        elea_library::ErrorKind::AlbumEntryForbidden => ffi::ErrorKind::AlbumEntryForbidden,
        elea_library::ErrorKind::SmartAlbum => ffi::ErrorKind::SmartAlbum,
        elea_library::ErrorKind::NotAlbumMember => ffi::ErrorKind::NotAlbumMember,
        elea_library::ErrorKind::AlbumNotShareable => ffi::ErrorKind::AlbumNotShareable,
        elea_library::ErrorKind::LinkGone => ffi::ErrorKind::LinkGone,
        elea_library::ErrorKind::LinkExpiryPast => ffi::ErrorKind::LinkExpiryPast,
        elea_library::ErrorKind::FuturePhotosNotAccepted => ffi::ErrorKind::FuturePhotosNotAccepted,
        elea_library::ErrorKind::CriteriaGone => ffi::ErrorKind::CriteriaGone,
        elea_library::ErrorKind::NotInAlbum => ffi::ErrorKind::NotInAlbum,
        elea_library::ErrorKind::DownloadsForbidden => ffi::ErrorKind::DownloadsForbidden,
        elea_library::ErrorKind::ServerFull => ffi::ErrorKind::ServerFull,
        elea_library::ErrorKind::CopiesTooLarge => ffi::ErrorKind::CopiesTooLarge,
        elea_library::ErrorKind::TooManyCopies => ffi::ErrorKind::TooManyCopies,
        elea_library::ErrorKind::CopiesGone => ffi::ErrorKind::CopiesGone,
        elea_library::ErrorKind::TextNotDrawable => ffi::ErrorKind::TextNotDrawable,
        elea_library::ErrorKind::DiskFull => ffi::ErrorKind::DiskFull,
        elea_library::ErrorKind::FolderForbidden => ffi::ErrorKind::FolderForbidden,
        elea_library::ErrorKind::FolderGone => ffi::ErrorKind::FolderGone,
        elea_library::ErrorKind::GuestFilesGone => ffi::ErrorKind::GuestFilesGone,
        elea_library::ErrorKind::GuestFilesNotReady => ffi::ErrorKind::GuestFilesNotReady,
        elea_library::ErrorKind::VersionGone => ffi::ErrorKind::VersionGone,
        elea_library::ErrorKind::VersionExists => ffi::ErrorKind::VersionExists,
        elea_library::ErrorKind::TooManyVersions => ffi::ErrorKind::TooManyVersions,
        elea_library::ErrorKind::InvalidVersionName => ffi::ErrorKind::InvalidVersionName,
        elea_library::ErrorKind::OriginalKept => ffi::ErrorKind::OriginalKept,
        elea_library::ErrorKind::VersionsUnsupported => ffi::ErrorKind::VersionsUnsupported,
        elea_library::ErrorKind::Other => ffi::ErrorKind::Other,
    }
}

fn image(image: elea_library::Image) -> ffi::Image {
    ffi::Image { width: image.width, height: image.height, pixels: image.pixels }
}

fn rendition(rendition: elea_library::Rendition) -> ffi::Rendition {
    let elea_library::Rendition { image: shown, version, stands_in } = rendition;
    ffi::Rendition { image: image(shown), version, stands_in }
}

fn image_size(size: ffi::ImageSize) -> elea_library::ImageSize {
    match size {
        ffi::ImageSize::Small => elea_library::ImageSize::Small,
        ffi::ImageSize::Large => elea_library::ImageSize::Large,
        ffi::ImageSize::Full => elea_library::ImageSize::Full,
        _ => elea_library::ImageSize::Regular,
    }
}

fn empty_image() -> ffi::Image {
    ffi::Image { width: 0, height: 0, pixels: Vec::new() }
}

#[cfg(test)]
mod tests {
    /// GCC up to 13 hands over an enum of 8 bits without clearing the rest of the register, which Rust relies on: it then
    /// takes one value for another.
    #[test]
    fn enums_fill_the_register_they_are_passed_in() {
        let lines: Vec<_> = include_str!("lib.rs").lines().collect();
        let enums = lines.windows(2).filter(|pair| pair[1].starts_with("    enum "));
        let narrow: Vec<_> =
            enums.clone().filter(|pair| pair[0].trim() != "#[repr(u32)]").map(|pair| pair[1]).collect();
        assert!(enums.count() > 0, "the enums of the bridge are not found any more");
        assert!(narrow.is_empty(), "without #[repr(u32)]: {narrow:?}");
    }
}
