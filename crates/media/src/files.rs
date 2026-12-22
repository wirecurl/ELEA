use std::path::{Path, PathBuf};

use crate::error::Error;

/// Resolves `path` to an absolute path of an existing regular file.
///
/// Absolute paths start with `/`, so no tool can mistake them for an option.
pub(crate) async fn regular_file(path: &Path) -> Result<PathBuf, Error> {
    let path = std::path::absolute(path)?;
    if tokio::fs::metadata(&path).await?.is_file() { Ok(path) } else { Err(Error::NotAFile { path }) }
}
