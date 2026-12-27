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

/// Joins the membership `m` of `$user` in the library with the id `$library`. It does not say that they see an asset.
macro_rules! in_library_of {
    ($library:literal, $user:literal) => {
        concat!("JOIN library_members m ON m.library_id = ", $library, " AND m.user_id = ", $user)
    };
}
pub(super) use in_library_of;
