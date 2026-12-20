//! This process's memory: kept out of others' reach, and given back once
//! freed.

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
                .context("Failed to keep other processes out of lexebot's");
        }
    }
    Ok(())
}

/// Gives the memory this process freed back to the system. glibc keeps
/// what a burst of work freed, such as a picture's decode, for later
/// allocations, and the home's cgroup is charged for it until it restarts.
/// Elsewhere it does nothing.
pub fn trim() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: Only returns free memory to the system.
        unsafe { libc::malloc_trim(0) };
    }
}
