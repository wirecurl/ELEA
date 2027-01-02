//! Starting programs through `elea-confine`, so that a flaw in a decoder reaches one file and not the library.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::{env, io};

use tokio::process::Command;

use crate::error::{Error, Tool};
use crate::process::stderr_tail;

/// How programs are kept to what they need on this system.
#[derive(Debug, Clone)]
pub struct Confine {
    helper: PathBuf,
    gap: Option<String>,
}

/// What a program reaches besides the system it runs on: no other file and no network.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reach<'a> {
    /// Files, and directories with all that is in them, to read.
    pub read: &'a [&'a Path],
    /// A directory of its own to write to.
    pub work: Option<&'a Path>,
}

/// What a program may take of the machine. By default as much as the server.
#[derive(Debug, Clone, Copy, Default)]
pub struct Share {
    /// The most address space, in bytes.
    pub memory: Option<u64>,
    /// How much it gives way to other programs, up to 19.
    pub nice: u8,
    /// Whether the system ends it before any other program when memory runs out.
    pub first_to_go: bool,
}

impl Confine {
    /// Has `helper`, the `elea-confine` program, find out what the kernel and the container allow. Blocks.
    pub fn new(helper: PathBuf) -> Result<Self, Error> {
        let tool = Tool::Confine;
        let output =
            std::process::Command::new(&helper).arg("--check").output().map_err(|source| match source.kind() {
                io::ErrorKind::NotFound => Error::ToolMissing { tool, path: helper.clone() },
                _ => Error::Spawn { tool, source },
            })?;
        if !output.status.success() {
            return Err(Error::Failed { tool, status: output.status.to_string(), stderr: stderr_tail(&output.stderr) });
        }
        let gap = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        Ok(Self { helper, gap: (!gap.is_empty()).then_some(gap) })
    }

    /// Why programs reach more than [`Reach`] says, when the system cannot keep them to all of it.
    #[must_use]
    pub fn gap(&self) -> Option<&str> {
        self.gap.as_deref()
    }

    /// The command that starts `program` with `reach` and `share`. Where there is a [`gap`](Self::gap), the program
    /// starts with what the system does enforce; anywhere else it only starts confined.
    pub fn command(&self, program: &Path, reach: Reach<'_>, share: Share) -> io::Result<Command> {
        let program = find(program)?;
        let mut command = Command::new(&self.helper);
        if self.gap.is_some() {
            command.arg("--best-effort");
        }
        if let Some(memory) = share.memory {
            command.arg("--memory").arg(memory.to_string());
        }
        if share.nice > 0 {
            command.arg("--nice").arg(share.nice.to_string());
        }
        if share.first_to_go {
            command.arg("--first-to-go");
        }
        for path in reach.read {
            command.arg("--read").arg(path);
        }
        if let Some(work) = reach.work {
            // Large pictures go through temporary files.
            command.arg("--work").arg(work).env("TMPDIR", work);
        }
        command.arg("--").arg(program);
        Ok(command)
    }
}

/// The absolute path of `program`, looked up on `PATH` when it is only a name.
fn find(program: &Path) -> io::Result<PathBuf> {
    let runs = |path: &PathBuf| {
        path.metadata().is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
    };
    let found = if program.components().nth(1).is_some() {
        Some(program.to_path_buf()).filter(runs)
    } else {
        env::split_paths(&env::var_os("PATH").unwrap_or_default()).map(|dir| dir.join(program)).find(runs)
    };
    std::path::absolute(found.ok_or(io::ErrorKind::NotFound)?)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::process::Stdio;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// With the helper cargo builds for the tests. It is in a directory above that of the test binary; how far above is
    /// cargo's own affair.
    pub(crate) fn confine() -> Confine {
        let test = env::current_exe().expect("the test binary");
        let helper = test.ancestors().map(|dir| dir.join("elea-confine")).find(|path| path.is_file());
        Confine::new(helper.expect("`cargo test -p elea-media` builds elea-confine")).expect("the helper runs")
    }

    #[test]
    fn programs_are_found_as_a_shell_finds_them() {
        assert!(find(Path::new("sh")).is_ok_and(|path| path.is_absolute() && path.ends_with("sh")));
        assert_eq!(find(Path::new("/bin/sh")).ok(), Some("/bin/sh".into()));
        let dir = tempfile::tempdir().expect("a temporary directory");
        let text = dir.path().join("text");
        std::fs::write(&text, "not a program").expect("written");
        for missing in [Path::new("elea-no-such-tool"), Path::new(""), dir.path(), &text] {
            let found = find(missing);
            assert!(found.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::NotFound), "{found:?}");
        }
    }

    #[test]
    fn a_helper_that_is_missing_or_fails_is_no_confinement() {
        let missing = Confine::new("/nonexistent/elea-confine".into());
        assert!(matches!(missing, Err(Error::ToolMissing { tool: Tool::Confine, .. })), "{missing:?}");
        let failing = Confine::new("false".into());
        assert!(matches!(failing, Err(Error::Failed { tool: Tool::Confine, .. })), "{failing:?}");
    }

    #[tokio::test]
    async fn a_program_can_be_the_first_to_go_when_memory_runs_out() {
        let own = std::fs::read_to_string("/proc/self/oom_score_adj").expect("read");
        for (first_to_go, expected) in [(false, own.trim()), (true, "1000")] {
            let share = Share { first_to_go, ..Share::default() };
            let mut command = confine().command(Path::new("cat"), Reach::default(), share).expect("found");
            let mut cat = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("started");
            let (mut stdin, mut stdout) = (cat.stdin.take().expect("stdin"), cat.stdout.take().expect("stdout"));
            // Once it answers it is `cat` and no longer the helper.
            stdin.write_all(b"x").await.expect("written");
            assert_eq!(stdout.read_u8().await.expect("read"), b'x');
            let path = format!("/proc/{}/oom_score_adj", cat.id().expect("it runs"));
            assert_eq!(std::fs::read_to_string(path).expect("read").trim(), expected);
            drop(stdin);
            assert!(cat.wait().await.expect("ended").success());
        }
    }

    #[test]
    fn a_gap_is_told_and_anywhere_else_nothing_starts_without_confinement() {
        let args = |confine: &Confine| {
            let command = confine.command(Path::new("/bin/sh"), Reach::default(), Share::default()).expect("found");
            command.as_std().get_args().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        let whole = Confine::new("true".into()).expect("a check that finds nothing");
        assert_eq!((whole.gap(), args(&whole)), (None, vec!["--".to_owned(), "/bin/sh".to_owned()]));
        // Stands in for a helper that finds something: it prints what it is asked.
        let partly = Confine::new("echo".into()).expect("a check that finds something");
        assert_eq!(partly.gap(), Some("--check"));
        assert_eq!(args(&partly), ["--best-effort", "--", "/bin/sh"]);
    }
}
