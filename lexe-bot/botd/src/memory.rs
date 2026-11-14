//! Keeping what a process holds in memory out of others' reach.

use std::io;

use anyhow::Context;

/// Keeps this process's memory out of core dumps, and on Linux out of
/// reach of the user's other processes: attaching to it and reading
/// `/proc/<pid>/mem` then take root, whatever `ptrace_scope` says. Its
/// children start without this, as `execve` resets it.
pub fn guard() -> anyhow::Result<()> {
    let none = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: Only sets a limit of this process.
    let set = unsafe { libc::setrlimit(libc::RLIMIT_CORE, &none) };
    if set != 0 {
        return Err(io::Error::last_os_error())
            .context("Failed to turn core dumps off");
    }
    #[cfg(target_os = "linux")]
    {
        // SAFETY: Only sets a flag of this process.
        let set = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0) };
        if set != 0 {
            return Err(io::Error::last_os_error())
                .context("Failed to keep other processes out of botd's");
        }
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn guarded_memory_dumps_no_core() {
        guard().unwrap();
        let mut limit = libc::rlimit {
            rlim_cur: 1,
            rlim_max: 1,
        };
        // SAFETY: Only reads a limit of this process into `limit`.
        assert_eq!(
            unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut limit) },
            0
        );
        assert_eq!((limit.rlim_cur, limit.rlim_max), (0, 0));
        #[cfg(target_os = "linux")]
        // SAFETY: Only reads a flag of this process.
        assert_eq!(unsafe { libc::prctl(libc::PR_GET_DUMPABLE) }, 0);
    }
}
