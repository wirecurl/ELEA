use std::io;
use std::path::Path;

use crate::error::{Error, Tool};

const STDERR_LIMIT: usize = 2000;

pub(crate) fn spawn_error(tool: Tool, program: &Path, source: io::Error) -> Error {
    if source.kind() == io::ErrorKind::NotFound {
        Error::ToolMissing { tool, path: program.to_path_buf() }
    } else {
        Error::Spawn { tool, source }
    }
}

/// The end of a tool's error output, where the reason for a failure usually is.
pub(crate) fn stderr_tail(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let text = text.trim();
    let mut start = text.len().saturating_sub(STDERR_LIMIT);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_tail_keeps_the_end_on_a_char_boundary() {
        let long = format!("{}ä{}", "x".repeat(10), "y".repeat(STDERR_LIMIT - 1));
        let tail = stderr_tail(long.as_bytes());
        assert!(tail.len() <= STDERR_LIMIT);
        assert!(tail.ends_with('y'));
        assert_eq!(stderr_tail(b"  short \n"), "short");
        assert_eq!(stderr_tail(&[0xff, b'a']), "\u{fffd}a");
    }
}
