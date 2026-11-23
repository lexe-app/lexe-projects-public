# A tenant's container booting in a slot, on a VM of the image's modules,
# started as hostd starts one (`hostd/src/runner.rs`): its two volumes,
# LUKS2 files here, made, opened and mounted as hostd does
# (`hostd/src/storage.rs`), then its container's unit. Checks that the
# start leaves the slot's routing in place and what the tenant serves
# listening, that a notification shows on its desktop, and that the stop
# needs no SIGKILL, and prints how long each step took, the CPU the start
# used, and the container's boot as its systemd saw it.
{ hostModules }:
{ lib, pkgs, ... }:
let
  cryptsetup = lib.getExe pkgs.cryptsetup;
  mkfs = lib.getExe' pkgs.e2fsprogs "mkfs.ext4";
  notifySend = lib.getExe' pkgs.libnotify "notify-send";
  xdotool = lib.getExe pkgs.xdotool;

  # Prints `<step> <ms>` for each step of the script.
  timer = ''
    set -euo pipefail
    ms() { echo $(($(date +%s%N) / 1000000)); }
    last=$(ms)
    step() {
      local now
      now=$(ms)
      echo "$1 $((now - last))"
      last=$now
    }
  '';

  # Makes the LUKS2 file `$1`, with key file `$2`, mapping it as `$3` while
  # it makes its ext4, then closes it. `$4` and `$5` are further arguments
  # to luksFormat and mkfs.ext4.
  makeVolume = pkgs.writeShellScript "lexe-cloud-make-volume" ''
    ${timer}
    file=$1 key=$2 name=$3
    mkdir -p "$(dirname "$file")"
    truncate -s 8G "$file"
    step create
    # shellcheck disable=SC2086
    ${cryptsetup} luksFormat --batch-mode --type luks2 \
      --pbkdf pbkdf2 --pbkdf-force-iterations 1000 $4 --key-file - "$file" < "$key"
    step luksFormat
    ${cryptsetup} open --type luks2 --key-file - "$file" "$name" < "$key"
    step open
    # shellcheck disable=SC2086
    ${mkfs} -q $5 "/dev/mapper/$name"
    step mkfs
    ${cryptsetup} close "$name"
    step close
  '';

  # Opens the LUKS2 file `$1` as `$2` with key file `$3`, and mounts it at
  # `$4` with options `$5`.
  openVolume = pkgs.writeShellScript "lexe-cloud-open-volume" ''
    ${timer}
    file=$1 name=$2 key=$3 mountpoint=$4
    ${cryptsetup} open --type luks2 --key-file - "$file" "$name" < "$key"
    step open
    mkdir -p "$mountpoint"
    # shellcheck disable=SC2086
    mount $5 "/dev/mapper/$name" "$mountpoint"
    step mount
  '';
in
{
  name = "lexe-cloud-tenant-boot";
  # As `tenant-service.nix`: the checking host has no KVM.
  requiredFeatures.kvm = false;
  # The image's modules set its `nixpkgs.pkgs`.
  node.pkgsReadOnly = false;

  nodes.host = {
    imports = hostModules;
    # hostd needs a vTPM, and the proxy the provider.
    systemd.services.lexe-cloud-hostd.serviceConfig.ExecStart =
      lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
    systemd.services.lexe-bot-provider-proxy.serviceConfig.ExecStart =
      lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
    environment.systemPackages = [ pkgs.cryptsetup ];
    # As `image.nix`: containers bind these in, from a host with no Nix.
    systemd.tmpfiles.rules = [
      "d /nix/var/nix/db 0755 root root -"
      "d /nix/var/nix/daemon-socket 0755 root root -"
    ];
    virtualisation = {
      cores = 4;
      memorySize = 4096;
      diskSize = 8192;
      # nspawn binds the store into containers idmapped, which the default
      # store, shared from the host over 9p, can't be. The image's store is
      # an erofs, as this one is.
      useNixStoreImage = true;
      writableStore = false;
    };
  };

  testScript = ''
    import time

    slot = "slot1"
    address = "10.231.2.2"
    unit = f"container@{slot}.service"
    # Each volume's file, where hostd mounts it, and the further arguments
    # hostd makes and mounts it with: luksFormat's, mkfs.ext4's, mount's.
    volumes = {
        "home": (
            "/var/lib/test/home.img",
            f"/run/lexe-cloud/homes/{slot}",
            ("", "", ""),
        ),
        "root": (
            "/var/lib/lexe-cloud/instances/i.img",
            f"/var/lib/nixos-containers/{slot}",
            ("--luks2-keyslots-size 256k", "-O ^has_journal", "-o noinit_itable"),
        ),
    }


    def timed(command):
        began = time.monotonic()
        host.succeed(command)
        return int((time.monotonic() - began) * 1000)


    def steps(output):
        return ", ".join(output.splitlines())


    # Makes, the first time, then opens each volume, as hostd does.
    def open_volumes(n):
        for name, (file, mountpoint, (luks, mkfs, mount)) in volumes.items():
            key = f"/var/lib/test/{name}.key"
            if n == 1:
                host.succeed(f"umask 077; head -c 64 /dev/urandom > {key}")
                made = host.succeed(
                    f"${makeVolume} {file} {key} lexe-cloud-new '{luks}' '{mkfs}'"
                )
                written = host.succeed(f"du -m {file}").split()[0]
                print(f"boot {n}: {name}: made: {steps(made)}; {written} MB written")
            opened = host.succeed(
                f"${openVolume} {file} lexe-cloud-{slot}-{name} {key} {mountpoint} '{mount}'"
            )
            print(f"boot {n}: {name}: opened: {steps(opened)}")
        home = volumes["home"][1]
        host.succeed(f"chown 1000:1000 {home}", f"chmod 700 {home}")


    def close_volumes():
        for name, (_, mountpoint, _) in volumes.items():
            host.succeed(f"umount {mountpoint}", f"cryptsetup close lexe-cloud-{slot}-{name}")


    # Starts the container as hostd does. Once the start returns, the slot
    # routes to the tenant and shapes its traffic, and its tool server and
    # desktop listen. The agent is as `tenant.nix` declares it.
    def boot(n):
        open_volumes(n)
        started = timed(f"systemctl start {unit}")
        cpu = int(host.succeed(f"systemctl show -P CPUUsageNSec {unit}")) // 1_000_000
        host.succeed(
            f"ip route show {address} | grep -q ve-{slot}",
            f"tc qdisc show dev ve-{slot} | grep -q cake",
        )
        for port in [3300, 5901]:
            host.succeed(f"bash -c 'exec 3<>/dev/tcp/{address}/{port}'")

        # The desktop's start varies most from boot to boot.
        run = f"lexe-cloud-tenant run {slot} --"
        desktop = dict(
            line.split("=")
            for line in host.succeed(
                f"{run} systemctl show lexe-cloud-desktop"
                " -p InactiveExitTimestampMonotonic -p ActiveEnterTimestampMonotonic"
            ).split()
        )
        desktop_ms = (
            int(desktop["ActiveEnterTimestampMonotonic"])
            - int(desktop["InactiveExitTimestampMonotonic"])
        ) // 1000
        print(
            f"boot {n}: systemctl start {started} ms, {desktop_ms} ms of it the desktop's,"
            f" {cpu} ms of CPU"
        )

        agent = host.succeed(f"{run} id agent").strip()
        assert agent == "uid=1000(agent) gid=1000(agent) groups=1000(agent),1(wheel)", agent
        home = host.succeed(f"{run} getent passwd agent").split(":")[5]
        assert home == "/home/agent", home
        host.succeed(f"lexe-cloud-tenant run {slot} --uid=agent -- sudo -n true")
        print(host.succeed(f"{run} systemd-analyze"))
        print(host.succeed(f"{run} systemd-analyze blame --no-pager | head -20"))
        print(host.succeed(f"{run} systemd-analyze critical-chain --no-pager"))


    # The agent's notification shows on the desktop, sent from outside the
    # session as its tools would, and no service of the session's bus has
    # failed for want of the display.
    def notify():
        agent = (
            f"lexe-cloud-tenant run {slot} --uid=agent --setenv=DISPLAY=:1"
            " --setenv=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus --"
        )
        host.succeed(f"{agent} ${notifySend} lexe.cloud 'A notification'")
        host.succeed(
            f"{agent} timeout 30 ${xdotool} search --sync --onlyvisible --class xfce4-notifyd"
        )
        journal = host.succeed(f"lexe-cloud-tenant run {slot} -- journalctl -b --no-pager")
        assert "cannot open display" not in journal


    # Stops it within its unit's TimeoutStopSec, 15 s, and so without
    # killing it, as hostd does as the tenant sleeps.
    def sleep(n):
        stopped = timed(f"systemctl stop {unit}")
        print(f"boot {n}: stop {stopped} ms")
        result = host.succeed(f"systemctl show -P Result {unit}").strip()
        assert result == "success", f"{unit} stopped with {result}"
        close_volumes()


    host.wait_for_unit("multi-user.target")
    host.succeed("mkdir -p /var/lib/test")

    with subtest("a tenant boots on new volumes"):
        boot(1)
        notify()
        sleep(1)

    with subtest("and again on the same ones"):
        for n in [2, 3]:
            boot(n)
            sleep(n)
  '';
}
