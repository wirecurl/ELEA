//! How much memory is free, for a model that takes much of it for a moment.

use std::fs;
use std::path::PathBuf;

#[derive(Debug)]
pub struct Memory {
    /// The directory of the cgroup that limits this process, as in a container.
    cgroup: Option<PathBuf>,
}

impl Memory {
    pub fn new(cgroup: Option<PathBuf>) -> Self {
        Self { cgroup }
    }

    /// The bytes this process can still take, or `None` when the system does not say.
    pub fn free(&self) -> Option<u64> {
        let machine = fs::read_to_string("/proc/meminfo").ok().and_then(|text| available(&text));
        let cgroup = self.cgroup.as_ref().and_then(|dir| {
            let read = |name: &str| fs::read_to_string(dir.join(name)).ok();
            left(&read("memory.max")?, &read("memory.current")?, &read("memory.stat")?)
        });
        match (machine, cgroup) {
            (Some(machine), Some(cgroup)) => Some(machine.min(cgroup)),
            (free, None) | (None, free) => free,
        }
    }
}

/// `MemAvailable` of `/proc/meminfo`, which counts what the kernel can give back.
fn available(meminfo: &str) -> Option<u64> {
    let line = meminfo.lines().find_map(|line| line.strip_prefix("MemAvailable:"))?;
    line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()?.checked_mul(1024)
}

/// What a cgroup with these files may still take. Files it read lie in memory until something else needs the place,
/// and count as taken.
fn left(max: &str, current: &str, stat: &str) -> Option<u64> {
    let max: u64 = max.trim().parse().ok()?;
    let current: u64 = current.trim().parse().ok()?;
    let files: u64 = stat
        .lines()
        .filter_map(|line| line.split_once(' '))
        .filter(|(name, _)| matches!(*name, "inactive_file" | "active_file"))
        .filter_map(|(_, bytes)| bytes.trim().parse::<u64>().ok())
        .sum();
    Some(max.saturating_sub(current.saturating_sub(files)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAT: &str = "anon 700\nfile 350\nshmem 50\ninactive_anon 0\ninactive_file 200\nactive_file 100\n";

    #[test]
    fn a_machine_has_what_it_says_is_available() {
        let meminfo = "MemTotal:        8029052 kB\nMemFree:  1 kB\nMemAvailable:    2048 kB\n";
        assert_eq!(available(meminfo), Some(2048 * 1024));
        for unknown in ["", "MemTotal: 5 kB\n", "MemAvailable: much\n", "MemAvailable: 18446744073709551615 kB\n"] {
            assert_eq!(available(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn a_cgroup_has_what_it_did_not_take_and_what_it_can_give_back() {
        assert_eq!(left("2000\n", "1050\n", STAT), Some(1250), "but not what programs share");
        assert_eq!(left("1000\n", "1050\n", "anon 1050\n"), Some(0), "over a limit that was lowered");
        assert_eq!(left("1000\n", "100\n", STAT), Some(1000), "the numbers are not of one moment");
        assert_eq!(left("max\n", "1050\n", STAT), None);
    }

    #[test]
    fn the_smaller_one_counts_and_one_that_cannot_be_read_does_not() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let machine = Memory::new(None).free().expect("Linux says how much is available");
        assert!(machine > 1300);
        assert!(Memory::new(Some(dir.path().to_owned())).free().is_some_and(|free| free > 1300), "no such files");

        for (name, text) in [("memory.max", "2000\n"), ("memory.current", "1050\n"), ("memory.stat", STAT)] {
            fs::write(dir.path().join(name), text).expect("written");
        }
        assert_eq!(Memory::new(Some(dir.path().to_owned())).free(), Some(1250));
    }
}
