# What a container may ask of its host's kernel, and what it sees of the
# container in the next slot, on a VM of the image's host modules with two
# slots' containers, started as hostd starts them but on tmpfs roots and
# without their homes (as `tenant-egress.nix`). With `kernel-probe`, beside
# this file, it checks:
#
# - from root in a container, that each system call host.nix denies
#   containers fails with EPERM, that a socket of each family but the
#   internet's, Unix's and netlink's fails with EAFNOSUPPORT, and that those
#   four work; and that a 32-bit program, whose `socketcall` would pass the
#   families' filter, can't run there though it runs on the host;
# - from root and the desktop's user in a container, that they reach no
#   Unix socket the host lists as its own, by its path, by a copy the
#   container sees, or by its abstract name; and that `/run/host`, which
#   nspawn fills, holds only what this test lists;
# - on the host, that modules are locked before hostd starts, that a module
#   not loaded by then can't be, and that sockets of the families whose
#   modules aren't loaded load none; and the kernel's settings;
# - that root in one container sees none of the other's processes, files,
#   System V and POSIX IPC objects, or its hostname;
# - that what a desktop needs still works in a container: a nested user
#   namespace and a mount in it, `sudo`, and the desktop's own firewall.
#
# Unlike the image, this host runs a Nix daemon, which containers reach and
# whose builds run outside them: what a container could do through it, the
# image can't, and this test doesn't show. The VM boots on QEMU's devices,
# so the modules loaded before the lock differ from those of the image on
# Azure; the lock and its list are the same.
{ hostModules }:
{ lib, pkgs, ... }:
let
  probe = pkgs.runCommandCC "kernel-probe" { } ''
    mkdir -p $out/bin
    $CC -O2 -Wall -Werror -o $out/bin/kernel-probe ${./kernel-probe.c}
  '';
  # A 32-bit program that does nothing.
  true32 = pkgs.pkgsi686Linux.runCommandCC "true32" { } ''
    mkdir -p $out/bin
    echo 'int main(void) { return 0; }' > true.c
    $CC -O2 -o $out/bin/true32 true.c
  '';
in
{
  name = "lexe-cloud-tenant-isolation";
  # As `tenant-service.nix`: the checking host has no KVM.
  requiredFeatures.kvm = false;
  # The image's modules set its `nixpkgs.pkgs`.
  node.pkgsReadOnly = false;

  nodes.host = {
    imports = hostModules;
    # hostd needs a vTPM, and the proxies their enclaves.
    systemd.services.lexe-cloud-hostd.serviceConfig.ExecStart =
      lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
    systemd.services.lexe-bot-provider-proxy.serviceConfig.ExecStart =
      lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
    systemd.services.lexe-bot-search-proxy.serviceConfig.ExecStart =
      lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
    # In the store, which containers share.
    environment.systemPackages = [
      probe
      true32
    ];
    # Containers bind in the host's Nix database, which nothing here makes:
    # registering the store image's paths fails, as the image is read-only.
    # The Nix daemon makes its socket's directory itself.
    systemd.tmpfiles.rules = [ "d /nix/var/nix/db 0755 root root -" ];
    virtualisation = {
      cores = 2;
      memorySize = 3072;
      # As `tenant-boot.nix`: nspawn binds the store into containers
      # idmapped, which a store shared from the host over 9p can't be.
      useNixStoreImage = true;
      writableStore = false;
    };
  };

  testScript = ''
    import shlex

    kernel_probe = "${probe}/bin/kernel-probe"
    true32 = "${true32}/bin/true32"
    slots = ["slot1", "slot2"]
    root = {s: f"lexe-cloud-tenant run {s} --" for s in slots}
    agent = {s: f"lexe-cloud-tenant run {s} --uid=agent --" for s in slots}


    # A probe's `<name> <result>` lines.
    def results(output):
        return dict(line.split(" ", 1) for line in output.strip().splitlines())


    # The socket files `run` finds, but under `/proc`, `/sys`, the store and
    # `pruned`, each to its device and inode.
    def socket_files(run, pruned):
        pruned = f"-path /proc -o -path /sys -o -path /nix/store {pruned}"
        found = host.succeed(
            f"{run} find / -ignore_readdir_race \\( {pruned} \\) -prune"
            " -o -type s -printf '%D:%i %p\\n'"
        )
        return {p: i for i, p in (line.split(" ", 1) for line in found.splitlines())}


    host.wait_for_unit("multi-user.target")

    with subtest("modules are locked before hostd starts"):
        host.succeed("test $(sysctl -n kernel.modules_disabled) = 1")
        locked, started = (
            int(host.succeed(f"systemctl show -P {p} {u}").strip())
            for p, u in [
                ("ActiveEnterTimestampMonotonic", "lexe-cloud-modules-lock"),
                ("ExecMainStartTimestampMonotonic", "lexe-cloud-hostd"),
            ]
        )
        assert 0 < locked < started, f"locked at {locked}, hostd started at {started}"
        host.succeed("modinfo dummy")
        host.fail("modprobe dummy")
        host.fail("lsmod | grep -qw dummy")

    with subtest("a socket of a family whose module isn't loaded loads none"):
        # Modules of families the probe tries, there to be loaded.
        host.succeed("modinfo af_key can rxrpc kcm")
        before = host.succeed("lsmod | sort")
        print(host.succeed(f"{kernel_probe} families"))
        assert host.succeed("lsmod | sort") == before, "a module loaded"

    with subtest("the kernel's settings"):
        for key, value in [
            ("kernel.io_uring_disabled", "2"),
            ("kernel.unprivileged_bpf_disabled", "1"),
            ("kernel.kexec_load_disabled", "1"),
            ("kernel.kptr_restrict", "2"),
            ("net.core.bpf_jit_harden", "2"),
            ("kernel.sysrq", "0"),
            ("dev.tty.ldisc_autoload", "0"),
        ]:
            assert host.succeed(f"sysctl -n {key}").strip() == value, key
        cmdline = host.succeed("cat /proc/cmdline").split()
        for param in ["slab_nomerge", "vsyscall=none", "debugfs=off"]:
            assert param in cmdline, param

    for s in slots:
        host.succeed(
            f"mkdir /var/lib/nixos-containers/{s}",
            f"mount -t tmpfs -o mode=755 {s} /var/lib/nixos-containers/{s}",
            f"systemctl start container@{s}",
        )

    with subtest("container root is denied the calls and the families"):
        calls = results(host.succeed(f"{root['slot1']} {kernel_probe} calls"))
        print(calls)
        assert set(calls.values()) == {"EPERM"}, calls
        families = results(host.succeed(f"{root['slot1']} {kernel_probe} families"))
        print(families)
        for family, result in families.items():
            expected = "ok" if family in {"1", "2", "10", "16"} else "EAFNOSUPPORT"
            assert result == expected, f"family {family}: {result}"
        host.succeed(true32)
        host.fail(f"{root['slot1']} {true32}")

    with subtest("a desktop reaches no socket of the host's"):
        # The host's Unix sockets, by path or `@<name>` if abstract: those it
        # listens on, those its socket units name (one whose condition this VM
        # fails listens on none), and those in its files but the containers'
        # own, in their roots and those they export through nspawn.
        print(host.succeed("ss -xlpn"))
        listening = {line.split()[4] for line in host.succeed("ss -xlnH").splitlines()}
        units = host.succeed("systemctl list-sockets --all --full --no-legend")
        named = {line.split()[0] for line in units.splitlines()}
        host_files = socket_files(
            "", "-o -path /var/lib/nixos-containers -o -path /run/systemd/nspawn/unix-export"
        )
        sockets = {s for s in listening | named | host_files.keys() if s[0] in "/@"}
        print("\n".join(sorted(sockets)))

        # The container's socket files, those of them that are the host's,
        # and the sockets bound in its own network namespace.
        seen = socket_files(root["slot1"], "")
        copies = {p for p, i in seen.items() if i in host_files.values()}
        unix = host.succeed(f"{root['slot1']} cat /proc/net/unix").splitlines()[1:]
        bound = {f[7] for f in (line.split(None, 7) for line in unix) if len(f) == 8}
        print(f"copies of the host's: {sorted(copies)}")

        # Each socket to try and each bound, to the path the container resolves
        # it to (its /var/run is /run), or to itself if abstract.
        tried = sorted(sockets | seen.keys())
        paths = sorted(p for p in bound.union(tried) if p[0] == "/")
        resolved = host.succeed(f"{root['slot1']} realpath -m -- {shlex.join(paths)}")
        real = {p: p for p in bound.union(tried)} | dict(zip(paths, resolved.splitlines()))
        own = {real[p] for p in bound}

        # Reached, and accepted.
        accepted = {
            # nspawn's, in `run_host` below.
            "/run/host/notify",
            # The host's Nix daemon's, the reach host.nix's header describes.
            # nixos-containers binds it in only on a host with Nix, as one
            # switched in place and this test's are; the image has none.
            "/nix/var/nix/daemon-socket/socket",
        }
        # Each socket, by the host's path and the container's, as root and as
        # the desktop's user: one reached outside the container's network
        # namespace, or through a copy of the host's, is the host's.
        reached: list[tuple[str, str, str]] = []
        for user, run in [("root", root["slot1"]), ("agent", agent["slot1"])]:
            connected = host.succeed(f"{run} {kernel_probe} connect {shlex.join(tried)}")
            print(f"as {user}:\n{connected}")
            for line in connected.splitlines():
                path, result = line.rsplit(" ", 1)
                foreign = real[path] in copies or real[path] not in own
                if result in {"stream", "seqpacket", "dgram", "EAGAIN"} and foreign:
                    reached.append((user, real[path], result))
        print(f"reached: {reached}")

        # What nspawn puts in the container's /run/host, each to its type.
        run_host = {
            # The host's os-release, read-only: the NixOS release the
            # container's own already gives, as they share the package set.
            "os-release": "f",
            # "systemd-nspawn", and the container's UUID.
            "container-manager": "f",
            "container-uuid": "f",
            # The container's boot ID, which nspawn draws at random and binds
            # over its /proc/sys/kernel/random/boot_id.
            "proc-sys-kernel-random-boot-id": "f",
            # The FIFO nspawn binds over the container's /proc/kmsg, which
            # nothing writes to: the container never reads the host's log.
            "proc-kmsg": "p",
            # nspawn's notify socket, which container root alone may write to.
            # nspawn takes only READY=1 and STATUS= from it, and only from the
            # container's PID 1, which container root controls anyway; it
            # takes no file descriptors, as its unit keeps none.
            "notify": "s",
            # The mount tunnel, the host's /run/systemd/nspawn/propagate/<slot>,
            # read-only, through which hostd brings the home in: empty here.
            "incoming": "d",
            # Where the container may put sockets for the host to reach.
            "unix-export": "d",
            # A node of each type no one may open, mode 0000 and the devices
            # 0:0, which systemd mounts over what it hides.
            "inaccessible": "d",
            "inaccessible/blk": "b",
            "inaccessible/chr": "c",
            "inaccessible/dir": "d",
            "inaccessible/fifo": "p",
            "inaccessible/reg": "f",
            "inaccessible/sock": "s",
        }
        listing = host.succeed(f"{root['slot1']} find /run/host -mindepth 1 -printf '%y %P\\n'")
        print(listing)
        found = {p: t for t, p in (line.split(" ", 1) for line in listing.splitlines())}

        assert all(path in accepted for _, path, _ in reached), reached
        assert found == run_host, found
        store_max = host.succeed("systemctl show -P FileDescriptorStoreMax container@slot1")
        assert store_max.strip() == "0", store_max

    with subtest("a container sees nothing of the other's"):
        host.succeed(
            f"systemd-run -M slot2 --unit=lexe-cloud-ipc {kernel_probe} ipc-make",
            f"{root['slot2']} sh -c 'echo slot2 > /tmp/lexe-probe-file'",
        )
        host.wait_until_succeeds(
            f"{root['slot2']} {kernel_probe} ipc-look | grep -c found | grep -qx 5"
        )
        assert "found" not in host.succeed(f"{root['slot1']} {kernel_probe} ipc-look")
        # `ipc-mak[e]` can't match grep's own command line.
        processes = "sh -c 'grep -qs \"ipc-mak[e]\" /proc/[0-9]*/cmdline'"
        host.succeed(f"{root['slot2']} {processes}")
        host.fail(f"{root['slot1']} {processes}")
        host.fail(
            f"{root['slot1']} find / -path /nix -prune -o -path /proc -prune"
            " -o -path /sys -prune -o -name lexe-probe-file -print | grep ."
        )
        hostname = host.succeed(f"{root['slot1']} hostname")
        host.succeed(f"{root['slot2']} hostname lexe-probe-slot2")
        assert host.succeed(f"{root['slot1']} hostname") == hostname

    with subtest("what a desktop needs still works"):
        host.succeed(
            f"{agent['slot1']} unshare -Urm sh -c"
            " 'mount -t tmpfs none /tmp && grep -q \" /tmp tmpfs \" /proc/self/mounts'",
            f"{agent['slot1']} /run/wrappers/bin/sudo -n true",
        )
        for iptables, port in [("iptables", 5901), ("ip6tables", 5999)]:
            for rule in [f"-p tcp --dport {port} -j nixos-fw-accept", "-j nixos-fw-accept"]:
                host.succeed(
                    f"{root['slot1']} {iptables} -I nixos-fw {rule}",
                    f"{root['slot1']} {iptables} -D nixos-fw {rule}",
                )
        host.succeed(f"{root['slot1']} systemctl restart firewall")
  '';
}
