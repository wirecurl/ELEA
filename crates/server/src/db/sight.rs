//! What a user sees: the assets of the libraries they belong to. A statement that shows an asset to somebody, counts it or
//! tells anything of it takes the condition from here, and only the code that changes memberships names them itself. The
//! other way to an asset, a shared album, is decided in [`super::album_access`], which asks here what the one who added
//! it sees.
//!
//! [`in_library_of!`] is for the rest: what belongs to a library as a person or a tombstone does, and whether the server
//! holds a file for somebody already.

/// Joins to a statement's asset `$asset` the membership `m` through which `$user` sees it, and so leaves out what they do
/// not see.
macro_rules! join_seen_by {
    ($asset:literal, $user:literal) => {
        concat!("JOIN library_members m ON m.library_id = ", $asset, ".library_id AND m.user_id = ", $user)
    };
}
pub(super) use join_seen_by;

/// Whether `$user` sees asset `$asset`.
macro_rules! seen_by {
    ($asset:literal, $user:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM library_members m WHERE m.library_id = ",
            $asset,
            ".library_id AND m.user_id = ",
            $user,
            ")"
        )
    };
}
pub(super) use seen_by;

/// Whether `$user` is enabled and sees asset `$asset`, for a statement about many assets of an album: the memberships of
/// all users are few and read once, not for every asset.
macro_rules! seen_by_enabled {
    ($asset:literal, $user:literal) => {
        concat!(
            "(",
            $user,
            ", ",
            $asset,
            ".library_id) IN (SELECT v.id, m.library_id FROM users v \
               JOIN library_members m ON m.user_id = v.id WHERE v.disabled_at IS NULL)"
        )
    };
}
pub(super) use seen_by_enabled;

/// Joins the membership `m` of `$user` in the library with the id `$library`. It does not say that they see an asset.
macro_rules! in_library_of {
    ($library:literal, $user:literal) => {
        concat!("JOIN library_members m ON m.library_id = ", $library, " AND m.user_id = ", $user)
    };
}
pub(super) use in_library_of;
