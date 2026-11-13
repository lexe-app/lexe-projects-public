//! What the host and its tenants' containers use, for the control plane:
//! the kernel's counters as they are, from `/proc` and from each slot
//! container's cgroup and veth. The control plane takes rates between
//! reports.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use anyhow::{Context, anyhow};
use lexe_cloud_core::hostd_api::{LoadReport, SlotLoad};

use crate::runner;

/// `/proc/stat`'s unit of time, which Linux fixes at 100 Hz for userspace.
const USER_HZ: u64 = 100;
/// Where nixos-containers' units run, `Slice=machine.slice`.
const CONTAINERS_CGROUP: &str = "sys/fs/cgroup/machine.slice";
/// The host's network interfaces, among them the host's end of each slot
/// container's veth, `ve-<slot>`.
const NET_DEVICES: &str = "sys/class/net";

/// Reads the host's load from under a root directory.
pub struct Load {
    /// `/` on a host; a fixture in tests.
    root: PathBuf,
    /// Every tenant slot.
    slots: Vec<String>,
}

impl Load {
    pub fn new(root: PathBuf, slots: Vec<String>) -> Self {
        Self { root, slots }
    }

    /// The host's load, and each running slot's.
    pub fn read(&self) -> anyhow::Result<LoadReport> {
        let stat = read(&self.root.join("proc/stat"))?;
        let (cpu_busy_usec, cpu_total_usec) = parse_proc_stat(&stat)?;
        let meminfo = read(&self.root.join("proc/meminfo"))?;
        let (mem_total_bytes, mem_available_bytes) = parse_meminfo(&meminfo)?;

        let mut slots = Vec::new();
        for slot in &self.slots {
            if let Some(load) = self.read_slot(slot)? {
                slots.push(load);
            }
        }
        Ok(LoadReport {
            cpu_busy_usec,
            cpu_total_usec,
            mem_total_bytes,
            mem_available_bytes,
            slots,
        })
    }

    /// `slot`'s load, if its container runs: a stopped one has no cgroup.
    fn read_slot(&self, slot: &str) -> anyhow::Result<Option<SlotLoad>> {
        let cgroup = self
            .root
            .join(CONTAINERS_CGROUP)
            .join(runner::container_unit(slot));
        let Some(cpu_stat) = read_if_exists(&cgroup.join("cpu.stat"))? else {
            return Ok(None);
        };
        let memory = read(&cgroup.join("memory.current"))?;

        // What the container sent is what the host's end of its veth
        // received. A container without a veth, as in dev, sent nothing we
        // can count.
        let rx_bytes = self
            .root
            .join(NET_DEVICES)
            .join(format!("ve-{slot}"))
            .join("statistics/rx_bytes");
        let sent_bytes = read_if_exists(&rx_bytes)?
            .map(|rx_bytes| parse_u64(rx_bytes.trim()))
            .transpose()?;

        Ok(Some(SlotLoad {
            slot: slot.to_owned(),
            cpu_usec: parse_cpu_stat(&cpu_stat)?,
            mem_bytes: parse_u64(memory.trim())?,
            sent_bytes,
        }))
    }
}

fn read(path: &Path) -> anyhow::Result<String> {
    fs::read_to_string(path)
        .with_context(|| format!("Failed to read {}", path.display()))
}

/// [`read`], or `None` if there is no such file.
fn read_if_exists(path: &Path) -> anyhow::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) =>
            Err(e).with_context(|| format!("Failed to read {}", path.display())),
    }
}

/// The CPU time in `/proc/stat`'s `cpu` line, summed over the CPUs, busy
/// and in all, in microseconds.
fn parse_proc_stat(stat: &str) -> anyhow::Result<(u64, u64)> {
    let line = stat
        .lines()
        .find_map(|line| line.strip_prefix("cpu "))
        .context("No cpu line in /proc/stat")?;
    let ticks = line
        .split_whitespace()
        .map(parse_u64)
        .collect::<anyhow::Result<Vec<_>>>()?;
    // user nice system idle iowait irq softirq steal; guest time is already
    // counted in user and nice.
    let [user, nice, system, idle, iowait, irq, softirq, steal, ..] = ticks[..]
    else {
        return Err(anyhow!("Short cpu line in /proc/stat: {line}"));
    };
    let busy = user + nice + system + irq + softirq + steal;
    let total = busy + idle + iowait;
    let usec = 1_000_000 / USER_HZ;
    Ok((busy * usec, total * usec))
}

/// `MemTotal` and `MemAvailable` in `/proc/meminfo`, in bytes.
fn parse_meminfo(meminfo: &str) -> anyhow::Result<(u64, u64)> {
    let field = |name: &str| {
        let kib = meminfo
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))
            .and_then(|value| value.trim().strip_suffix(" kB"))
            .with_context(|| format!("No {name} in /proc/meminfo"))?;
        Ok::<_, anyhow::Error>(parse_u64(kib.trim())? * 1024)
    };
    Ok((field("MemTotal")?, field("MemAvailable")?))
}

/// `usage_usec` in a cgroup's `cpu.stat`.
fn parse_cpu_stat(cpu_stat: &str) -> anyhow::Result<u64> {
    let usage = cpu_stat
        .lines()
        .find_map(|line| line.strip_prefix("usage_usec "))
        .context("No usage_usec in cpu.stat")?;
    parse_u64(usage)
}

fn parse_u64(s: &str) -> anyhow::Result<u64> {
    s.parse().with_context(|| format!("Not a number: {s}"))
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;

    /// A host with two CPUs, 8 GiB and slots 1 to 3, of which slots 1 and
    /// 2 run, and only slot 1 has a veth.
    pub(crate) fn fixture() -> Load {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/load");
        let slots = ["slot1", "slot2", "slot3"].map(str::to_owned).to_vec();
        Load::new(root, slots)
    }

    /// What [`fixture`] reports.
    pub(crate) fn fixture_report() -> LoadReport {
        LoadReport {
            // (1972315 + 163890 + 1826253 + 25719) ticks of 10 ms.
            cpu_busy_usec: 39_881_770_000,
            // And 86646951 + 230047 ticks idle.
            cpu_total_usec: 908_651_750_000,
            mem_total_bytes: 8_131_116 * 1024,
            mem_available_bytes: 5_242_880 * 1024,
            slots: vec![
                SlotLoad {
                    slot: "slot1".to_owned(),
                    cpu_usec: 81_234_567,
                    mem_bytes: 1_610_612_736,
                    sent_bytes: Some(4_831_838_208),
                },
                // Running without a veth, as in dev.
                SlotLoad {
                    slot: "slot2".to_owned(),
                    cpu_usec: 1_234_567,
                    mem_bytes: 268_435_456,
                    sent_bytes: None,
                },
            ],
        }
    }

    #[test]
    fn reads_the_fixture() {
        assert_eq!(fixture().read().unwrap(), fixture_report());
    }

    #[test]
    fn rejects_what_it_cannot_parse() {
        assert!(parse_proc_stat("cpu  1 2 3\n").is_err());
        assert!(parse_proc_stat("cpu0 1 2 3 4 5 6 7 8 9 10\n").is_err());
        assert!(parse_meminfo("MemTotal: 1 kB\n").is_err());
        assert!(parse_meminfo("MemTotal: 1 MB\nMemAvailable: 1 kB\n").is_err());
        assert!(parse_cpu_stat("user_usec 1\n").is_err());
        assert!(parse_cpu_stat("usage_usec -1\n").is_err());

        let missing = Load::new("/nonexistent".into(), Vec::new());
        let err = missing.read().unwrap_err();
        assert!(format!("{err:#}").contains("/proc/stat"), "{err:#}");
    }
}
