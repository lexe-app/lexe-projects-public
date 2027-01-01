//! A private command ([`Exec::private`]) on a cloud computer, whose tool
//! server runs commands as they are: util-linux's `unshare` and `mount` make
//! it a mount namespace of its own, where it can change only folders in
//! memory.
//!
//! [`Exec::private`]: crate::computer::Exec::private

/// Runs the rest of its arguments in new namespaces, by way of `$1`, which
/// is [`INNER`]. `unshare` kills them once it is killed.
const OUTER: &str = r#"
    inner=$1 uid=$(id -u) gid=$(id -g)
    shift
    exec unshare --user --map-root-user --mount --ipc --pid --fork \
        --kill-child -- sh -c "$inner" sh "$uid" "$gid" "$@"
"#;

/// Makes every mount read-only but the folders in memory, which it mounts,
/// hides each socket where a service listens that could do a command's work
/// outside, such as the Nix daemon, and runs its arguments from the third on
/// as user `$1` and group `$2`, in a user namespace that can't undo that. It
/// runs nothing unless each mount is as it should be.
///
/// `/proc` stays writable, as the last `unshare` writes its `uid_map` there.
const INNER: &str = r#"
    fail() {
        echo "Not run: this computer can't keep a command in memory" >&2
        exit 126
    }
    uid=$1 gid=$2 start=$PWD
    shift 2
    cat /proc/self/mountinfo | while read -r _ _ _ _ mount _; do
        mount=$(printf %b "$mount")
        case $mount in /proc | /proc/* | /dev/pts) continue ;; esac
        mount -o remount,bind,ro "$mount" 2>/dev/null
    done
    for memory in /tmp /var/tmp /dev/shm; do
        [ ! -d "$memory" ] ||
            mount -t tmpfs -o mode=1777 tmpfs "$memory" || fail
    done
    while read -r _ _ _ _ _ _ _ socket; do
        [ ! -S "$socket" ] || mount --bind /dev/null "$socket" || fail
    done < /proc/net/unix || fail
    awk '
        { options[$5] = $6 }
        END {
            open = "^(/proc(/.*)?|/dev/pts|/tmp|/var/tmp|/dev/shm)$"
            for (mount in options)
                if (options[mount] !~ /^ro(,|$)/ && mount !~ open) exit 1
        }
    ' /proc/self/mountinfo || fail
    cd "$start" 2>/dev/null || cd /
    exec unshare --user --map-user="$uid" --map-group="$gid" -- \
        setpriv --no-new-privs -- "$@"
"#;

/// What runs `command` as a private one.
pub(super) fn argv(command: Vec<String>) -> Vec<String> {
    let wrapper = ["sh", "-c", OUTER, "sh", INNER].map(str::to_owned);
    wrapper.into_iter().chain(command).collect()
}

#[cfg(test)]
mod test {
    use super::*;

    /// The command comes last, each of its arguments as it was, and the
    /// shells take the scripts.
    #[test]
    fn the_command_is_kept_as_it_was() {
        let command = ["bash", "-c", "echo \"$1\" 'a b'"].map(str::to_owned);
        let argv = argv(command.to_vec());
        assert_eq!(argv[argv.len() - 3..], command);
        for script in [OUTER, INNER] {
            let parse = ["-n", "-c", script];
            let parsed = std::process::Command::new("sh").args(parse).status();
            assert!(parsed.unwrap().success());
        }
    }
}
