use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::error::{Error, Tool};

const STDERR_LIMIT: usize = 2000;
/// Runs a program, given as the first argument, with an address space of 2 GiB, in which a video of 8K still decodes.
const CONFINED: &str = "ulimit -v 2097152 && ulimit -c 0 && exec \"$0\" \"$@\"";

/// The command to start a tool. A confined one has little memory and refuses what it was not tested with against
/// hostile files. A shell sets the limits, and gives its process to the tool.
pub(crate) fn command(program: &Path, confined: bool) -> Command {
    if !confined {
        return Command::new(program);
    }
    let mut command = Command::new("sh");
    command.args(["-c", CONFINED]).arg(program);
    // Each thread's own arena takes 64 MiB of the address space.
    command.envs([("VIPS_BLOCK_UNTRUSTED", "1"), ("MALLOC_ARENA_MAX", "2")]);
    command
}

/// Runs a tool to completion and returns its standard output.
///
/// Both pipes are drained concurrently, so a chatty tool cannot block on a full pipe. The child is
/// killed when the timeout expires or the future is dropped.
pub(crate) async fn run(
    tool: Tool,
    program: &Path,
    confined: bool,
    args: &[OsString],
    envs: &[(&str, String)],
    timeout: Duration,
) -> Result<Vec<u8>, Error> {
    let child = command(program, confined)
        .args(args)
        .envs(envs.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|source| spawn_error(tool, program, source))?;
    let output = tokio::time::timeout(timeout, child.wait_with_output())
        .await
        .map_err(|_| Error::Timeout { tool, timeout })?
        .map_err(|source| Error::Spawn { tool, source })?;
    if !output.status.success() {
        return Err(Error::Failed { tool, status: output.status.to_string(), stderr: stderr_tail(&output.stderr) });
    }
    Ok(output.stdout)
}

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

    fn args(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[tokio::test]
    async fn a_tool_that_overruns_is_stopped() {
        let started = std::time::Instant::now();
        let result = run(Tool::Vips, Path::new("sleep"), false, &args(&["10"]), &[], Duration::from_millis(100)).await;
        assert!(matches!(result, Err(Error::Timeout { tool: Tool::Vips, .. })), "{result:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn output_failures_and_missing_programs_are_typed() {
        let output = run(
            Tool::Vips,
            Path::new("sh"),
            false,
            &args(&["-c", "echo $X; echo noise >&2"]),
            &[("X", "set".into())],
            Duration::from_secs(10),
        )
        .await;
        assert_eq!(output.ok(), Some(b"set\n".to_vec()));
        let failed = run(
            Tool::Ffmpeg,
            Path::new("sh"),
            false,
            &args(&["-c", "echo broken >&2; exit 3"]),
            &[],
            Duration::from_secs(10),
        )
        .await;
        assert!(
            matches!(&failed, Err(Error::Failed { tool: Tool::Ffmpeg, stderr, .. }) if stderr == "broken"),
            "{failed:?}"
        );
        let missing =
            run(Tool::Ffprobe, Path::new("/nonexistent/ffprobe"), false, &[], &[], Duration::from_secs(10)).await;
        assert!(matches!(missing, Err(Error::ToolMissing { tool: Tool::Ffprobe, .. })));
    }

    #[tokio::test]
    async fn large_output_on_both_pipes_does_not_block() {
        let script = "head -c 1000000 /dev/zero; head -c 1000000 /dev/zero >&2";
        let output =
            run(Tool::Vips, Path::new("sh"), false, &args(&["-c", script]), &[], Duration::from_secs(10)).await;
        assert_eq!(output.map(|output| output.len()).ok(), Some(1_000_000));
    }

    #[tokio::test]
    async fn a_confined_tool_gets_its_arguments_unchanged_and_only_so_much_memory() {
        let confined = |script: &'static str, more: &'static [&'static str]| async move {
            let args = args(&[&["-c", script], more].concat());
            run(Tool::Vips, Path::new("sh"), true, &args, &[], Duration::from_secs(10)).await
        };
        let limits = confined("ulimit -v; ulimit -c; echo $VIPS_BLOCK_UNTRUSTED", &[]).await;
        assert_eq!(limits.ok(), Some(b"2097152\n0\n1\n".to_vec()));
        let arguments = confined("printf '%s|' \"$0\" \"$@\"", &["$(id)", "a b", "; exit 1", "*"]).await;
        assert_eq!(arguments.ok(), Some(b"$(id)|a b|; exit 1|*|".to_vec()));
    }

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
