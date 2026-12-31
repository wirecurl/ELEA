//! `elea-confine` takes from itself all that a program does not need and then becomes that program, which cannot take
//! it back: it sees the system it runs on, what it is given and nothing else, and reaches no network.
//!
//! Landlock keeps it to its files. seccomp refuses what Landlock leaves open or only closes on newer kernels: sockets
//! of any kind, signals to other processes, and the owner, mode, times and attributes of files.

use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsString;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use landlock::{
    ABI, Access, AccessFs, BitFlags, LandlockStatus, PathBeneath, PathFd, Ruleset, RulesetAttr, RulesetCreatedAttr,
    RulesetStatus, make_bitflags,
};
use rustix::process::{Resource, Rlimit, nice, setrlimit};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule,
};

const USAGE: &str = "usage: elea-confine --check
       elea-confine [--best-effort] [--memory <bytes>] [--nice <0 to 19>] [--first-to-go] [--read <path>]... [--work <dir>] -- <program> [<argument>...]";

/// The first that can keep a file from being emptied, of Linux 6.2.
const LANDLOCK: ABI = ABI::V3;

/// What programs need to start, load their parts and count processors. `/etc` and `/proc` hold secrets as well, so of
/// them only what is named here. What a system does not have is left out.
const SYSTEM: &[&str] = &[
    "/bin",
    "/lib",
    "/lib64",
    "/usr/bin",
    "/usr/lib",
    "/usr/lib64",
    "/usr/libexec",
    "/usr/share",
    "/usr/local/bin",
    "/usr/local/lib",
    "/usr/local/share",
    "/etc/ImageMagick-6",
    "/etc/ImageMagick-7",
    "/etc/fonts",
    "/etc/ld.so.cache",
    "/etc/localtime",
    "/etc/perl",
    "/var/cache/fontconfig",
    "/proc/cpuinfo",
    "/proc/filesystems",
    "/proc/meminfo",
    "/proc/self/status",
    "/proc/sys/vm/overcommit_memory",
    "/sys/devices/system/cpu",
    "/sys/devices/system/node",
    "/dev/random",
    "/dev/urandom",
    "/dev/zero",
];

const READ: BitFlags<AccessFs> = make_bitflags!(AccessFs::{ReadFile | ReadDir});
const RUN: BitFlags<AccessFs> = make_bitflags!(AccessFs::{ReadFile | ReadDir | Execute});
const WORK: BitFlags<AccessFs> =
    make_bitflags!(AccessFs::{ReadFile | ReadDir | WriteFile | Truncate | MakeReg | MakeDir | RemoveFile | RemoveDir});

fn main() -> ExitCode {
    let request = match Request::parse(std::env::args_os().skip(1)) {
        Ok(request) => request,
        Err(message) => {
            eprintln!("{message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let result = match request {
        Request::Check => check(),
        Request::Run(run) => run.become_program(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("elea-confine: {error}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug, PartialEq)]
enum Request {
    /// Print why programs cannot be confined as they should be, and nothing when they can.
    Check,
    Run(Run),
}

#[derive(Debug, Default, PartialEq)]
struct Run {
    /// Whether to start the program although the system cannot confine it as it should.
    best_effort: bool,
    /// The most address space it may take, in bytes. With a limit it leaves no core dump either.
    memory: Option<u64>,
    /// How much it gives way to other programs.
    nice: u8,
    /// Whether the kernel ends it before any other when memory runs out.
    first_to_go: bool,
    read: Vec<PathBuf>,
    work: Option<PathBuf>,
    program: PathBuf,
    args: Vec<OsString>,
}

impl Request {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self, String> {
        let mut run = Run::default();
        let mut first = true;
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or_else(|| format!("{} needs a value", arg.display()));
            match arg.to_str() {
                Some("--check") if first => {
                    return if args.next().is_none() {
                        Ok(Self::Check)
                    } else {
                        Err("--check stands alone".to_owned())
                    };
                }
                Some("--best-effort") => run.best_effort = true,
                Some("--memory") => {
                    let bytes = value()?.to_str().and_then(|bytes| bytes.parse().ok());
                    run.memory = Some(bytes.ok_or("--memory takes a number of bytes")?);
                }
                Some("--nice") => {
                    let nice = value()?.to_str().and_then(|nice| nice.parse().ok()).filter(|nice| *nice < 20);
                    run.nice = nice.ok_or("--nice takes a number from 0 to 19")?;
                }
                Some("--first-to-go") => run.first_to_go = true,
                Some("--read") => run.read.push(value()?.into()),
                Some("--work") => run.work = Some(value()?.into()),
                Some("--") => {
                    run.program = args.next().ok_or("the program is missing")?.into();
                    run.args = args.collect();
                    return Ok(Self::Run(run));
                }
                _ => return Err(format!("unknown argument: {}", arg.display())),
            }
            first = false;
        }
        Err("the program is missing".to_owned())
    }
}

fn check() -> Result<(), Box<dyn Error>> {
    if let Some(gap) = confine(&[])? {
        println!("{gap}");
    }
    Ok(())
}

impl Run {
    /// Only returns when that failed.
    fn become_program(self) -> Result<(), Box<dyn Error>> {
        if let Some(bytes) = self.memory {
            setrlimit(Resource::As, Rlimit { current: Some(bytes), maximum: Some(bytes) })?;
            setrlimit(Resource::Core, Rlimit { current: Some(0), maximum: Some(0) })?;
        }
        if self.nice > 0 {
            nice(self.nice.into())?;
        }
        if self.first_to_go {
            // Without it the program works as well, and another one may be ended in its stead.
            let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
        }
        let mut grants = Vec::new();
        for path in installation(&self.program)? {
            grants.extend(PathFd::new(path).ok().map(|path| (path, RUN)));
        }
        for path in &self.read {
            grants.push((PathFd::new(path)?, READ));
        }
        if let Some(work) = &self.work {
            grants.push((PathFd::new(work)?, WORK));
        }
        match confine(&grants)? {
            Some(gap) if !self.best_effort => Err(gap.into()),
            _ => {
                let error = Command::new(&self.program).args(self.args).exec();
                Err(format!("cannot run {}: {error}", self.program.display()).into())
            }
        }
    }
}

/// The program, and for one outside the directories of the system what it was installed with: `lib` beside it, or `bin`
/// and `lib` beside its directory.
fn installation(program: &Path) -> io::Result<Vec<PathBuf>> {
    let program = program.canonicalize()?;
    let dir = program.parent().unwrap_or(Path::new("/"));
    let beside = ["lib", "../lib", "../bin"].map(|name| dir.join(name));
    Ok(std::iter::once(program).chain(beside).collect())
}

/// Leaves this process, and what it becomes, with the system and `grants`. Returns what the system does not enforce of
/// that, if anything.
fn confine(grants: &[(PathFd, BitFlags<AccessFs>)]) -> Result<Option<String>, Box<dyn Error>> {
    let system: Vec<_> = SYSTEM.iter().filter_map(|path| PathFd::new(path).ok()).collect();
    let null = PathFd::new("/dev/null")?;
    let mut ruleset = Ruleset::default().handle_access(AccessFs::from_all(LANDLOCK))?.create()?;
    for path in &system {
        ruleset = ruleset.add_rule(rule(path, RUN)?)?;
    }
    ruleset = ruleset.add_rule(rule(&null, make_bitflags!(AccessFs::{ReadFile | WriteFile | Truncate}))?)?;
    for (path, access) in grants {
        ruleset = ruleset.add_rule(rule(path, *access)?)?;
    }
    let status = ruleset.restrict_self()?;
    let files = (status.ruleset != RulesetStatus::FullyEnforced).then_some(match status.landlock {
        LandlockStatus::NotImplemented => "the kernel or the container does not let Landlock through",
        LandlockStatus::NotEnabled => "the kernel was started without Landlock",
        LandlockStatus::Available { .. } => "Landlock can do it all only from Linux 6.2 on",
    });
    let calls = refuse_calls().err().map(|error| format!("seccomp does not work: {error}"));
    let gaps: Vec<_> = files.map(str::to_owned).into_iter().chain(calls).collect();
    Ok((!gaps.is_empty()).then(|| gaps.join("; ")))
}

/// Landlock takes no rights of a directory for a file.
fn rule(path: &PathFd, access: BitFlags<AccessFs>) -> io::Result<PathBeneath<&PathFd>> {
    let is_dir = std::fs::File::from(std::os::fd::AsFd::as_fd(path).try_clone_to_owned()?).metadata()?.is_dir();
    Ok(PathBeneath::new(path, if is_dir { access } else { access & AccessFs::from_file(LANDLOCK) }))
}

fn refuse_calls() -> Result<(), seccompiler::Error> {
    let filter = SeccompFilter::new(
        refused_calls(std::process::id())?.into_iter().collect(),
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EPERM.cast_unsigned()),
        std::env::consts::ARCH.try_into()?,
    )?;
    seccompiler::apply_filter(&BpfProgram::try_from(filter)?)
}

/// The system calls to refuse, some only with other arguments than allowed ones. `pid` is the program's own.
fn refused_calls(pid: u32) -> Result<BTreeMap<i64, Vec<SeccompRule>>, seccompiler::BackendError> {
    let mut always = vec![
        // The network, D-Bus and every other service behind a socket. io_uring opens them without this call.
        libc::SYS_socket,
        libc::SYS_io_uring_setup,
        libc::SYS_pidfd_send_signal,
        libc::SYS_tkill,
        // What Landlock does not look at: a file only read can be shut to its owner, or opened to everybody.
        libc::SYS_fchmod,
        libc::SYS_fchmodat,
        libc::SYS_fchmodat2,
        libc::SYS_fchown,
        libc::SYS_fchownat,
        libc::SYS_utimensat,
        libc::SYS_setxattr,
        libc::SYS_lsetxattr,
        libc::SYS_fsetxattr,
        libc::SYS_removexattr,
        libc::SYS_lremovexattr,
        libc::SYS_fremovexattr,
        SETXATTRAT,
        REMOVEXATTRAT,
        FILE_SETATTR,
    ];
    #[cfg(target_arch = "x86_64")]
    always.extend([
        libc::SYS_chmod,
        libc::SYS_chown,
        libc::SYS_lchown,
        libc::SYS_utime,
        libc::SYS_utimes,
        libc::SYS_futimesat,
    ]);
    // A program may abort itself.
    let others = |allowed: &[u32]| {
        let conditions = allowed
            .iter()
            .map(|&pid| SeccompCondition::new(0, SeccompCmpArgLen::Dword, SeccompCmpOp::Ne, u64::from(pid)));
        Ok(vec![SeccompRule::new(conditions.collect::<Result<_, _>>()?)?])
    };
    let mut calls: BTreeMap<_, _> = always.into_iter().map(|call| (call, Vec::new())).collect();
    for call in [libc::SYS_kill, libc::SYS_tgkill, libc::SYS_rt_sigqueueinfo, libc::SYS_rt_tgsigqueueinfo] {
        calls.insert(call, others(&[pid])?);
    }
    // 0 is the caller here.
    calls.insert(libc::SYS_prlimit64, others(&[0, pid])?);
    #[cfg(target_arch = "x86_64")]
    calls.extend(calls.clone().into_iter().map(|(call, rules)| (call | X32, rules)));
    Ok(calls)
}

/// Numbers the libc crate does not know yet, the same on every architecture.
const SETXATTRAT: i64 = 463;
const REMOVEXATTRAT: i64 = 466;
const FILE_SETATTR: i64 = 469;
/// Marks the calls of programs with short pointers, which some kernels take from any program and which would pass the
/// filter under their own numbers.
#[cfg(target_arch = "x86_64")]
const X32: i64 = 0x4000_0000;

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Request, String> {
        Request::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn what_follows_the_dashes_belongs_to_the_program() {
        let expected = Run {
            best_effort: true,
            memory: Some(1024),
            nice: 19,
            first_to_go: true,
            read: vec!["/a b".into(), "--work".into()],
            work: Some("/w".into()),
            program: "/bin/x".into(),
            args: vec!["--read".into(), "--".into(), "-y".into()],
        };
        let args = [
            "--best-effort",
            "--memory",
            "1024",
            "--nice",
            "19",
            "--first-to-go",
            "--read",
            "/a b",
            "--read",
            "--work",
            "--work",
            "/w",
            "--",
        ];
        assert_eq!(parse(&[&args[..], &["/bin/x", "--read", "--", "-y"]].concat()), Ok(Request::Run(expected)));
        assert_eq!(parse(&["--check"]), Ok(Request::Check));
    }

    #[test]
    fn half_a_request_starts_nothing() {
        for wrong in [
            &[][..],
            &["--"],
            &["--read"],
            &["--work", "/w"],
            &["--memory", "lots", "--", "/bin/x"],
            &["--memory", "-1", "--", "/bin/x"],
            &["--nice", "20", "--", "/bin/x"],
            &["--nice", "-1", "--", "/bin/x"],
            &["--check", "--", "/bin/x"],
            &["--best-effort", "--check"],
            &["/bin/x"],
        ] {
            assert!(parse(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn a_program_of_its_own_brings_what_is_beside_it() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let root = dir.path().canonicalize().expect("resolved");
        std::fs::create_dir_all(root.join("tool/bin")).expect("created");
        std::fs::write(root.join("tool/bin/x"), "").expect("written");
        std::os::unix::fs::symlink(root.join("tool/bin/x"), root.join("link")).expect("linked");
        let bin = root.join("tool/bin");
        let expected = vec![bin.join("x"), bin.join("lib"), bin.join("../lib"), bin.join("../bin")];
        assert_eq!(installation(&root.join("link")).ok(), Some(expected));
        assert!(installation(&root.join("nothing")).is_err());
    }
}
