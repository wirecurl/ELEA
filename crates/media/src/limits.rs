//! How much media work to run at once, from the memory and processors the process may use.

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

const GIB: u64 = 1024 * 1024 * 1024;
/// Memory kept for the server itself, SQLite and the page cache.
const RESERVED: u64 = 3 * GIB / 2;
/// What one job may take at its peak: a full-size RAW or HEIC decode, or a transcode.
const PER_JOB: u64 = 768 * 1024 * 1024;
/// Further threads hardly make changing the colours of a photo faster.
const AWAITED_THREADS: NonZeroUsize = NonZeroUsize::new(4).unwrap();
/// Assumed when the limit cannot be read: the smallest machine Elea supports.
const FLOOR: u64 = 4 * GIB;

/// The concurrency media work should run with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// How many media jobs (a metadata read, a rendering, a transcode) to run in parallel.
    pub jobs: NonZeroUsize,
    /// Whether the memory takes one job more than `jobs`, because the processors are the limit.
    pub room_for_another: bool,
    /// Threads each tool may use, so that all jobs together keep to the processors.
    pub threads_per_job: NonZeroUsize,
    /// Threads to change the colours of a photo with, for which somebody waits.
    pub threads_awaited: NonZeroUsize,
}

impl Limits {
    /// Limits for the memory and processors available to this process (cgroup v2 limits
    /// included, as inside a container).
    #[must_use]
    pub fn detect() -> Self {
        let cpus = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
        let cgroup = memory_cgroup().and_then(|dir| std::fs::read_to_string(dir.join("memory.max")).ok());
        let meminfo = std::fs::read_to_string("/proc/meminfo").ok();
        Self::for_resources(memory_limit(cgroup.as_deref(), meminfo.as_deref()), cpus)
    }

    /// Limits for `memory` bytes (unknown: the 4 GB floor) and `cpus` processors.
    #[must_use]
    pub fn for_resources(memory: Option<u64>, cpus: NonZeroUsize) -> Self {
        let memory = memory.unwrap_or(FLOOR);
        let by_memory = usize::try_from(memory.saturating_sub(RESERVED) / PER_JOB).unwrap_or(usize::MAX);
        let jobs = NonZeroUsize::new(by_memory.min(cpus.get())).unwrap_or(NonZeroUsize::MIN);
        let threads_per_job = NonZeroUsize::new(cpus.get() / jobs).unwrap_or(NonZeroUsize::MIN);
        let threads_awaited = cpus.min(AWAITED_THREADS).max(threads_per_job);
        Self { jobs, room_for_another: by_memory > jobs.get(), threads_per_job, threads_awaited }
    }
}

/// The directory of the cgroup v2 that limits the memory of this process, and in which the kernel says how much is taken.
#[must_use]
pub fn memory_cgroup() -> Option<PathBuf> {
    let own = std::fs::read_to_string("/proc/self/cgroup").ok();
    let own =
        own.as_deref().and_then(cgroup_path).map(|path| Path::new("/sys/fs/cgroup").join(path.trim_start_matches('/')));
    // Inside a container it is where all of them are outside.
    own.into_iter().chain([PathBuf::from("/sys/fs/cgroup")]).find(|dir| dir.join("memory.max").is_file())
}

/// The process's cgroup v2 path from `/proc/self/cgroup` (the `0::` line).
fn cgroup_path(text: &str) -> Option<&str> {
    text.lines().find_map(|line| line.strip_prefix("0::")).map(str::trim).filter(|path| path.starts_with('/'))
}

/// The smaller of the cgroup's `memory.max` and the machine's `MemTotal`.
fn memory_limit(cgroup_max: Option<&str>, meminfo: Option<&str>) -> Option<u64> {
    let cgroup = cgroup_max.and_then(|text| text.trim().parse::<u64>().ok());
    let total = meminfo.and_then(|text| {
        let line = text.lines().find_map(|line| line.strip_prefix("MemTotal:"))?;
        let kibibytes: u64 = line.trim().strip_suffix("kB")?.trim().parse().ok()?;
        kibibytes.checked_mul(1024)
    });
    match (cgroup, total) {
        (Some(cgroup), Some(total)) => Some(cgroup.min(total)),
        (limit, None) | (None, limit) => limit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpus(count: usize) -> NonZeroUsize {
        NonZeroUsize::new(count).expect("non-zero")
    }

    #[test]
    fn jobs_follow_memory_and_processors() {
        let limits = |memory, count| {
            let limits = Limits::for_resources(memory, cpus(count));
            (limits.jobs.get(), limits.room_for_another, limits.threads_per_job.get(), limits.threads_awaited.get())
        };
        assert_eq!(limits(Some(4 * GIB), 4), (3, false, 1, 4), "a Raspberry Pi 5 with 4 GB");
        assert_eq!(limits(Some(4 * GIB), 3), (3, false, 1, 3), "the memory takes these three and no more");
        assert_eq!(limits(Some(4 * GIB), 2), (2, true, 1, 2), "the processors are the limit");
        assert_eq!(limits(Some(8 * GIB), 4), (4, true, 1, 4));
        assert_eq!(limits(Some(32 * GIB), 16), (16, true, 1, 4));
        assert_eq!(limits(Some(4 * GIB), 12), (3, false, 4, 4));
        assert_eq!(limits(Some(2 * GIB), 8), (1, false, 8, 8), "below the floor one job still runs");
        assert_eq!(limits(Some(0), 1), (1, false, 1, 1));
        assert_eq!(limits(None, 8), (3, false, 2, 4), "unknown memory counts as the floor");
        assert_eq!(limits(Some(u64::MAX), 2), (2, true, 1, 2));
    }

    #[test]
    fn memory_is_the_smaller_of_cgroup_and_machine() {
        let meminfo = "MemTotal:        8029052 kB\nMemFree:  1 kB\n";
        assert_eq!(memory_limit(Some("4294967296\n"), Some(meminfo)), Some(4 * GIB));
        assert_eq!(memory_limit(Some("max\n"), Some(meminfo)), Some(8_029_052 * 1024));
        assert_eq!(memory_limit(Some("17179869184"), Some(meminfo)), Some(8_029_052 * 1024));
        assert_eq!(memory_limit(None, Some(meminfo)), Some(8_029_052 * 1024));
        assert_eq!(memory_limit(Some("1073741824"), None), Some(GIB));
        assert_eq!(memory_limit(None, Some("MemTotal: lots\n")), None);
        assert_eq!(memory_limit(None, None), None);
    }

    #[test]
    fn the_cgroup_path_comes_from_the_unified_hierarchy() {
        assert_eq!(cgroup_path("0::/system.slice/elea.service\n"), Some("/system.slice/elea.service"));
        assert_eq!(cgroup_path("12:memory:/old\n0::/\n"), Some("/"));
        assert_eq!(cgroup_path("12:memory:/docker/abc\n"), None);
        assert_eq!(cgroup_path(""), None);
    }
}
