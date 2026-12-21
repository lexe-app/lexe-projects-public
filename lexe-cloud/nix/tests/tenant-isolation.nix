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
    kernel_probe = "${probe}/bin/kernel-probe"
    true32 = "${true32}/bin/true32"
    slots = ["slot1", "slot2"]
    root = {s: f"lexe-cloud-tenant run {s} --" for s in slots}
    agent = {s: f"lexe-cloud-tenant run {s} --uid=agent --" for s in slots}


    # A probe's `<name> <result>` lines.
    def results(output):
        return dict(line.split(" ", 1) for line in output.strip().splitlines())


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
