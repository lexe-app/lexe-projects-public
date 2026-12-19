//! `lexe-cloud-scope <program> [<arg>...]`: runs `program` in a Landlock
//! domain of its own, which can't connect to an abstract unix socket or
//! signal a process outside it. Each container service's unit runs its
//! command through it (`host.nix`), as the services share the host's network
//! namespace, and with it every abstract socket on the host.
//!
//! It refuses to run `program` unscoped: the scopes need Landlock's ABI 6,
//! Linux 6.12's.

use std::{
    env,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, ExitCode},
};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let Some(program) = args.next() else {
        eprintln!("Usage: lexe-cloud-scope <program> [<arg>...]");
        return ExitCode::from(2);
    };
    if let Err(e) = landlock::enter() {
        eprintln!("lexe-cloud-scope: {e:#}");
        return ExitCode::FAILURE;
    }

    // Only returns if it fails.
    let e = Command::new(&program).args(args).exec();
    let program = Path::new(&program).display();
    eprintln!("lexe-cloud-scope: Failed to run {program}: {e}");
    ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
mod landlock {
    use std::{
        io, mem,
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
        ptr,
    };

    use anyhow::{Context, ensure};

    /// `struct landlock_ruleset_attr`.
    #[repr(C)]
    struct RulesetAttr {
        handled_access_fs: u64,
        handled_access_net: u64,
        scoped: u64,
    }

    /// `LANDLOCK_CREATE_RULESET_VERSION`.
    const VERSION: libc::c_uint = 1;
    /// `LANDLOCK_SCOPE_ABSTRACT_UNIX_SOCKET`.
    const ABSTRACT_UNIX_SOCKET: u64 = 1;
    /// `LANDLOCK_SCOPE_SIGNAL`.
    const SIGNAL: u64 = 2;
    /// The first version of Landlock's ABI with scopes, Linux 6.12's.
    const SCOPES: libc::c_long = 6;

    /// Puts this process, and what it execs, in a domain of both scopes,
    /// which handles no file or network access.
    pub(super) fn enter() -> anyhow::Result<()> {
        // SAFETY: Given no attributes and this flag, the call only returns
        // the ABI's version.
        let version = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                ptr::null::<RulesetAttr>(),
                0_usize,
                VERSION,
            )
        };
        if version < 0 {
            let e = io::Error::last_os_error();
            return Err(e).context("The kernel has no Landlock");
        }
        ensure!(
            version >= SCOPES,
            "The kernel's Landlock ABI is {version}, which has no scopes"
        );

        let attr = RulesetAttr {
            handled_access_fs: 0,
            handled_access_net: 0,
            scoped: ABSTRACT_UNIX_SOCKET | SIGNAL,
        };
        let size = mem::size_of::<RulesetAttr>();
        // SAFETY: `attr` is a ruleset's attributes, of `size` bytes.
        let ruleset = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                &raw const attr,
                size,
                0_u32,
            )
        };
        if ruleset < 0 {
            let e = io::Error::last_os_error();
            return Err(e).context("Failed to create the ruleset");
        }
        let ruleset = i32::try_from(ruleset).context("Not a descriptor")?;
        // SAFETY: The call returned a new descriptor, which nothing else
        // owns.
        let ruleset = unsafe { OwnedFd::from_raw_fd(ruleset) };

        // Landlock needs no-new-privileges first, which the unit sets too.
        let (on, unused): (libc::c_ulong, libc::c_ulong) = (1, 0);
        // SAFETY: The call takes no pointer.
        let set = unsafe {
            libc::prctl(libc::PR_SET_NO_NEW_PRIVS, on, unused, unused, unused)
        };
        if set < 0 {
            let e = io::Error::last_os_error();
            return Err(e).context("Failed to set no-new-privileges");
        }
        // SAFETY: `ruleset` is a ruleset's descriptor, open until dropped.
        let restricted = unsafe {
            libc::syscall(
                libc::SYS_landlock_restrict_self,
                ruleset.as_raw_fd(),
                0_u32,
            )
        };
        if restricted < 0 {
            let e = io::Error::last_os_error();
            return Err(e).context("Failed to enter the scopes");
        }
        Ok(())
    }
}

#[cfg(not(target_os = "linux"))]
mod landlock {
    pub(super) fn enter() -> anyhow::Result<()> {
        anyhow::bail!("Landlock is Linux's")
    }
}
