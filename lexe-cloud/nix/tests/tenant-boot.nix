# A container booting in a slot, on a VM of the image's modules,
# started as hostd starts one (`hostd/src/runner.rs`): its instance volume,
# a LUKS2 file here, made, opened and mounted as hostd does
# (`hostd/src/storage.rs`), then its unit, which boots as far
# as it does without its home; then its home, another, brought into the
# running container by a unit sandboxed as hostd is, once another such
# unit has grown its ext4 to fill its file, which grows between the first
# two boots as a data disk grows while detached. Checks that the
# machine is `desktop` in every slot, that nothing needing the home runs
# before it arrives, that the start leaves the slot's routing in place and
# what the container serves listening, VNC's port by one rule, again once
# the container's firewall restarts, that the home keeps the agent's files
# as uid 1000 on disk in another slot too and reserves no blocks for root,
# grown or not, that a notification shows on its desktop, that the agent
# keeps a secret in the Secret Service and finds it at the next boot, that
# Brave, opened in it, quits cleanly at the stop although it runs outside
# the desktop's unit, and shows its page again when opened at the next boot,
# though its lock then names another machine, that the stop needs no
# SIGKILL, even with the agent's xfconfd, which the desktop's panel calls as
# it exits, stopped first, and that it kills the agent's programs that
# ignore SIGTERM: the session's 5 s in, and the user manager's services 2 s
# after; and prints how long each step took, the CPU the start used, the
# container's boot as its systemd saw it, and the program and the service
# each stop waited for longest, or what it killed and what that was doing.
{ hostModules }:
{ lib, pkgs, ... }:
let
  cryptsetup = lib.getExe pkgs.cryptsetup;
  mkfs = lib.getExe' pkgs.e2fsprogs "mkfs.ext4";
  dumpe2fs = lib.getExe' pkgs.e2fsprogs "dumpe2fs";
  secretTool = lib.getExe' pkgs.libsecret "secret-tool";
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

  # Waits until each of ports `$2`... of address `$1` accepts, and prints
  # `<port> <ms>` for each, in ms since it began. A port the container's
  # firewall drops would hang a connect, so each try is bounded.
  waitPorts = pkgs.writeShellScript "lexe-cloud-wait-ports" ''
    ${timer}
    address=$1
    shift
    began=$(ms)
    for port in "$@"; do
      (
        until timeout 0.2 bash -c "exec 3<>/dev/tcp/$address/$port" 2>/dev/null; do
          sleep 0.02
        done
        echo "$port $(($(ms) - began))"
      ) &
    done
    wait
  '';

  # Brings the home of the container in slot `$1` into its running container
  # as hostd's `bring_in_home` does: idmapped with the container's user
  # namespace, through nspawn's mount tunnel, then marked.
  bringIn = pkgs.writeShellScript "lexe-cloud-bring-in" ''
    ${timer}
    slot=$1
    leader=$(machinectl show --property=Leader --value "$slot")
    step leader
    tunnel=/run/systemd/nspawn/propagate/$slot/home
    mkdir -m 700 "$tunnel"
    mount --bind -o "X-mount.idmap=/proc/$leader/ns/user" \
      "/run/lexe-cloud/homes/$slot" "$tunnel"
    step mount
    touch "$tunnel.ready"
  '';

  # Grows the ext4 on slot `$1`'s home, open and mounted, to fill its
  # mapping if it is smaller, as hostd's `open_home` does, and prints the
  # old and new sizes, or the size it fills.
  growHome = pkgs.writeShellScript "lexe-cloud-grow-home" ''
    set -euo pipefail
    device=/dev/mapper/lexe-cloud-$1-home
    field() { dumpe2fs -h "$device" 2>/dev/null | sed -n "s/^$1: *//p"; }
    blocks=$(field "Block count")
    block_size=$(field "Block size")
    mapped=$(blockdev --getsize64 "$device")
    if ((mapped / block_size > blocks)); then
      resize2fs "$device"
      grown=$(field "Block count")
      echo "grew from $((blocks * block_size >> 20)) to $((grown * block_size >> 20)) MiB"
    else
      echo "fills $((blocks * block_size >> 20)) MiB"
    fi
  '';

  # A program that ignores SIGTERM, and a way to start it as the agent in
  # the desktop's unit: root moves the shell that starts it there.
  stubborn = pkgs.writeShellScript "lexe-cloud-stubborn" ''
    trap "" TERM
    exec ${pkgs.coreutils}/bin/sleep infinity
  '';
  stubbornInDesktop = pkgs.writeShellScript "lexe-cloud-stubborn-in-desktop" ''
    set -e
    echo $$ > /sys/fs/cgroup/system.slice/lexe-cloud-desktop.service/cgroup.procs
    ${lib.getExe' pkgs.util-linux "setpriv"} --reuid=agent --regid=agent --init-groups \
      ${stubborn} </dev/null >/dev/null 2>&1 &
  '';

  # Lists, every 100 ms until container `$1` stops, the programs where its
  # desktop's stop looks for them: in the desktop's unit and the agent's
  # user manager. Each as `<s since boot> <pid> <cgroup> <comm>`, the
  # cgroup as the container sees it.
  sampler = pkgs.writeShellScript "lexe-cloud-sample-desktop" ''
    shopt -s globstar nullglob
    root=/sys/fs/cgroup$(systemctl show -P ControlGroup "container@$1.service")/payload
    manager=$root/user.slice/user-1000.slice/user@1000.service
    exec {pause}<> <(:)
    while [[ -d $root ]]; do
      read -r now _ < /proc/uptime
      for procs in "$root"/system.slice/lexe-cloud-desktop.service/cgroup.procs \
        "$manager"/**/cgroup.procs; do
        mapfile -t pids < "$procs" || continue
        cgroup=''${procs#"$root"/}
        cgroup=''${cgroup%/cgroup.procs}
        for pid in "''${pids[@]}"; do
          read -r comm < "/proc/$pid/comm" && echo "$now $pid $cgroup $comm"
        done
      done 2>/dev/null
      read -rt 0.1 -u "$pause"
    done
  '';

  # Once container `$1`'s desktop stop script has run 4.5 s, prints each
  # of the session's programs still running, as the script finds them,
  # with its threads' kernel stacks, then their backtraces: what a program
  # the stop kills was waiting for. It waits for the script without
  # forking, so as not to slow the stop. A backtrace stops its program for
  # up to about a second in a slow VM, so that one about to exit could
  # pass the kill at 5 s for it: hence only of those still running 4.5 s
  # in. It leaves the user manager's services alone: a program may be
  # waiting for one, which the script asks only once the session's
  # programs are gone.
  stuck = pkgs.writeShellScript "lexe-cloud-stuck-programs" ''
    PATH=${lib.makeBinPath [ pkgs.coreutils ]}:$PATH
    shopt -s nullglob
    root=/sys/fs/cgroup$(systemctl show -P ControlGroup "container@$1.service")/payload
    unit=$root/system.slice/lexe-cloud-desktop.service
    manager=$root/user.slice/user-1000.slice/user@1000.service
    exec {pause}<> <(:)
    # The script's file name, after its interpreter on its command line.
    script=
    while [[ -z $script && -d $unit ]]; do
      mapfile -t pids < "$unit/cgroup.procs"
      for pid in "''${pids[@]}"; do
        args=()
        mapfile -d "" args < "/proc/$pid/cmdline"
        [[ ''${args[1]-} == /*-lexe-cloud-desktop-stop ]] && script=''${args[1]##*/}
      done 2>/dev/null
      read -rt 0.1 -u "$pause"
    done
    [[ -n $script ]] || exit 0
    # Its comm, which its turns share.
    turn=''${script:0:15}
    sleep 4.5
    read -r now _ < /proc/uptime
    echo "== $now s since boot"
    left=()
    for procs in "$unit/cgroup.procs" "$manager"/*.slice/{,*.slice/}*.scope/cgroup.procs; do
      mapfile -t pids < "$procs" || continue
      for pid in "''${pids[@]}"; do
        read -r comm < "/proc/$pid/comm" || continue
        [[ $comm == Xvnc || $comm == "$turn" || $comm == lexe-cloud-desk ]] && continue
        left+=("$pid")
        echo "== $pid $comm ''${procs#"$root"/}"
        for task in /proc/$pid/task/*; do
          read -r thread < "$task/comm"
          mapfile -t frames < "$task/stack"
          echo "-- ''${task##*/} $thread"
          printf '%s\n' "''${frames[@]}"
        done
      done
    done 2>/dev/null

    # Their backtraces, all at once: each takes up to 1 s in a slow VM.
    traces=$(mktemp -d)
    for pid in "''${left[@]}"; do
      timeout 10 ${lib.getExe' pkgs.elfutils "eu-stack"} -p "$pid" > "$traces/$pid" 2>&1 &
    done
    wait
    read -r now _ < /proc/uptime
    cat "$traces"/*
    echo "== $now s since boot, the backtraces taken"
    rm -r "$traces"
  '';

  # Traces every SIGTERM and SIGKILL as it is sent and as it is taken, and
  # every exec and exit, by the clock /proc/uptime reads, each with its
  # task's process.
  traceStart = pkgs.writeShellScript "lexe-cloud-trace-start" ''
    set -e
    cd /sys/kernel/tracing
    echo 0 > tracing_on
    echo boot > trace_clock
    echo 1 > options/record-tgid
    for event in signal/signal_generate signal/signal_deliver; do
      echo 'sig == 9 || sig == 15' > "events/$event/filter"
      echo 1 > "events/$event/enable"
    done
    echo 1 > events/sched/sched_process_exec/enable
    echo 1 > events/sched/sched_process_exit/enable
    echo > trace
    echo 1 > tracing_on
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

  nodes.host =
    { config, ... }:
    let
      # Runs `script` with slot `%i`, sandboxed and with the tools hostd
      # has, its output in `/run/<name>-%i`.
      asHostd =
        name: script:
        let
          hostd = config.systemd.services.lexe-cloud-hostd;
        in
        {
          inherit (hostd) path;
          serviceConfig =
            removeAttrs hostd.serviceConfig [
              "ExecStart"
              "ExecStartPre"
              "KillSignal"
              "Restart"
              "RestartSec"
              "TimeoutStopSec"
            ]
            // {
              Type = "oneshot";
              ExecStart = "${script} %i";
              StandardOutput = "truncate:/run/${name}-%i";
              StandardError = "journal";
            };
        };
    in
    {
      imports = hostModules;
      # hostd needs a vTPM, and the proxies their enclaves.
      systemd.services.lexe-cloud-hostd.serviceConfig.ExecStart =
        lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
      # Grows slot `%i`'s home, and brings it in.
      systemd.services."lexe-cloud-grow-home@" = asHostd "lexe-cloud-grow-home" growHome;
      systemd.services."lexe-cloud-bring-in@" = asHostd "lexe-cloud-bring-in" bringIn;
      systemd.services.lexe-bot-provider-proxy.serviceConfig.ExecStart =
        lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
      systemd.services.lexe-bot-search-proxy.serviceConfig.ExecStart =
        lib.mkForce "${pkgs.coreutils}/bin/sleep infinity";
      environment.systemPackages = [ pkgs.cryptsetup ];
      # Containers bind in the host's Nix database, which nothing here makes:
      # registering the store image's paths fails, as the image is read-only.
      # The Nix daemon makes its socket's directory itself.
      systemd.tmpfiles.rules = [ "d /nix/var/nix/db 0755 root root -" ];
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
    import re
    import time


    def timed(command):
        began = time.monotonic()
        host.succeed(command)
        return int((time.monotonic() - began) * 1000)


    def steps(output):
        return ", ".join(output.splitlines())


    # Brave's directory in the home, and its profile's in the container.
    brave_dir = ".config/BraveSoftware/Brave-Browser"
    brave_profile = f"/home/agent/{brave_dir}/Default"
    # How Brave last exited, as its next start reads it.
    brave_exit = f"jq -r .profile.exit_type {brave_profile}/Preferences"
    # A page of the agent's, and its title, which Brave's window shows.
    page = "/home/agent/tenant-boot.html"
    page_title = "A page to come back to"


    # A slot's container, as hostd puts it there.
    class Slot:
        def __init__(self, name, address):
            self.name = name
            self.address = address
            self.unit = f"container@{name}.service"
            self.run = f"lexe-cloud-tenant run {name} --"
            self.agent = f"lexe-cloud-tenant run {name} --uid=agent --"
            # The agent, on its desktop's display and bus.
            self.desktop = (
                f"lexe-cloud-tenant run {name} --uid=agent --setenv=DISPLAY=:1"
                " --setenv=DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus --"
            )
            self.home = f"/run/lexe-cloud/homes/{name}"
            self.root = f"/var/lib/nixos-containers/{name}"
            self.tunnel = f"/run/systemd/nspawn/propagate/{name}/home"
            # Each volume's file, where hostd mounts it, and the further
            # arguments hostd makes and mounts it with: luksFormat's,
            # mkfs.ext4's, mount's.
            self.volumes = {
                "home": (
                    "/var/lib/test/home.img",
                    self.home,
                    ("", "-m 0", "-o nosuid,nodev"),
                ),
                "root": (
                    "/var/lib/lexe-cloud/instances/i.img",
                    self.root,
                    ("--luks2-keyslots-size 256k", "-O ^has_journal", "-o noinit_itable"),
                ),
            }

        # Makes, the first time, then opens volume `volume`, as hostd does.
        def open(self, n, volume):
            file, mountpoint, (luks, mkfs, mount) = self.volumes[volume]
            key = f"/var/lib/test/{volume}.key"
            if n == 1:
                host.succeed(f"umask 077; head -c 64 /dev/urandom > {key}")
                made = host.succeed(
                    f"${makeVolume} {file} {key} lexe-cloud-new '{luks}' '{mkfs}'"
                )
                written = host.succeed(f"du -m {file}").split()[0]
                print(f"boot {n}: {volume}: made: {steps(made)}; {written} MB written")
            opened = host.succeed(
                f"${openVolume} {file} lexe-cloud-{self.name}-{volume} {key} {mountpoint} '{mount}'"
            )
            print(f"boot {n}: {volume}: opened: {steps(opened)}")

        # Unmounts the home's copy in the tunnel, clears the tunnel and
        # closes the volumes, as hostd does once the container has stopped.
        # nspawn's exit removed the mark, and stopped at the mount.
        def close(self):
            host.succeed(
                f"umount {self.tunnel}",
                f"test ! -e {self.tunnel}.ready",
                f"rmdir {self.tunnel}",
            )
            for volume, (_, mountpoint, _) in self.volumes.items():
                host.succeed(
                    f"umount {mountpoint}", f"cryptsetup close lexe-cloud-{self.name}-{volume}"
                )


    # How many rules of the container's firewall open VNC's port.
    def vnc_rules(slot):
        return host.succeed(f"{slot.run} iptables -S nixos-fw").count("--dport 5901")


    # Brave left its profile lock as it quit, a link naming this machine,
    # `desktop`, and its process. Points it at another machine, as in a
    # home from when each desktop was named after its slot.
    def lock_brave_elsewhere(slot):
        lock = f"{slot.home}/{brave_dir}/SingletonLock"
        held = host.succeed(f"readlink {lock}").strip()
        assert re.fullmatch(r"desktop-\d+", held), held
        host.succeed(f"ln -sfn slot9-1 {lock}", f"chown -h 1000:1000 {lock}")


    # Starts the container as hostd does: on its root, as far as it boots
    # without its home, then brings its home in, its Brave lock first
    # pointed elsewhere if `brave_elsewhere`. Once its tool server and
    # desktop listen, the slot routes to the container and shapes its traffic.
    # The agent is as `tenant.nix` declares it.
    def boot(n, slot, brave_elsewhere=False):
        run = slot.run
        slot.open(n, "root")
        started = timed(f"systemctl start {slot.unit}")
        cpu_booted = int(host.succeed(f"systemctl show -P CPUUsageNSec {slot.unit}")) // 1_000_000

        # The machine is `desktop` in every slot, before the home arrives.
        hostname = host.succeed(f"{run} hostname").strip()
        assert hostname == "desktop", hostname

        # Nothing that needs the home runs yet, and what root writes there
        # lands on the root, to be hidden once the home is in.
        host.succeed(f"{run} systemctl is-active lexe-cloud-boot.target")
        for waiting in [
            "multi-user.target",
            "user@1000.service",
            "lexe-cloud-desktop.service",
            "lexebot-computer.service",
            "lexe-cloud-audio.socket",
            "lexe-cloud-browser.service",
            "tinfoil-proxy.service",
            "claude-code-router.path",
        ]:
            host.fail(f"{run} systemctl is-active --quiet {waiting}")
        host.fail(f"{run} mountpoint -q /home/agent")
        host.succeed(f"{run} touch /home/agent/before")
        # Nor is VNC's port open: the firewall started without the desktop.
        assert vnc_rules(slot) == 0

        slot.open(n, "home")
        host.succeed(f"systemctl start lexe-cloud-grow-home@{slot.name}")
        grown = host.succeed(f"cat /run/lexe-cloud-grow-home-{slot.name}").strip()
        print(f"boot {n}: home: {grown}")
        # The home reserves no blocks for root, as made and once grown.
        reserved = host.succeed(
            f"${dumpe2fs} -h /dev/mapper/lexe-cloud-{slot.name}-home 2>/dev/null"
            " | sed -n 's/^Reserved block count: *//p'"
        ).strip()
        assert reserved == "0", (n, reserved)
        home = slot.home
        host.succeed(f"chown 1000:1000 {home}", f"chmod 700 {home}")
        if brave_elsewhere:
            lock_brave_elsewhere(slot)
        arrived = time.monotonic()
        brought = timed(f"systemctl start lexe-cloud-bring-in@{slot.name}")
        status, ports = host.execute(f"timeout 60 ${waitPorts} {slot.address} 3300 5901 5903")
        if status != 0:
            for command in [
                f"findmnt -R /run/systemd/nspawn/propagate/{slot.name}",
                f"{run} findmnt -R /run/host",
                f"{run} systemctl status --no-pager lexe-cloud-home.path lexe-cloud-home.service",
                f"{run} journalctl -b --no-pager -n 80",
            ]:
                print(command, host.execute(f"{command} 2>&1"))
            raise Exception(f"not listening: {ports}")
        listening = int((time.monotonic() - arrived) * 1000)
        bring_in = host.succeed(f"cat /run/lexe-cloud-bring-in-{slot.name}")
        cpu = int(host.succeed(f"systemctl show -P CPUUsageNSec {slot.unit}")) // 1_000_000
        print(
            f"boot {n} in {slot.name}: booted without the home {started} ms"
            f" ({cpu_booted} ms of CPU); home in {brought} ms ({steps(bring_in)});"
            f" listening {listening} ms from the home's arrival ({steps(ports)});"
            f" {cpu} ms of CPU in all"
        )

        host.succeed(
            f"ip route show {slot.address} | grep -q ve-{slot.name}",
            f"tc qdisc show dev ve-{slot.name} | grep -q cake",
        )
        assert vnc_rules(slot) == 1

        # The desktop's start varies most from boot to boot.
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
        print(f"boot {n}: {desktop_ms} ms the desktop's")

        # The home is the data disk's, idmapped: its files are uid 1000's on
        # disk and the agent's in the container, whichever slot wrote them,
        # and what root wrote before is hidden.
        host.succeed(f"{run} test ! -e /home/agent/before", f"test ! -e {home}/before")
        if n > 1:
            host.succeed(f"{slot.agent} test -O /home/agent/probe")
        host.succeed(f"{slot.agent} touch /home/agent/probe")
        owner = host.succeed(f"stat -c %u:%g {home}/probe").strip()
        assert owner == "1000:1000", owner
        options = host.succeed(f"{run} findmnt -no OPTIONS /home/agent").strip()
        print(f"boot {n}: /home/agent: {options}")

        agent = host.succeed(f"{run} id agent").strip()
        assert agent == "uid=1000(agent) gid=1000(agent) groups=1000(agent),1(wheel)", agent
        home_dir = host.succeed(f"{run} getent passwd agent").split(":")[5]
        assert home_dir == "/home/agent", home_dir
        host.succeed(f"{slot.agent} sudo -n true")
        print(host.succeed(f"{run} systemd-analyze"))
        print(host.succeed(f"{run} systemd-analyze blame --no-pager | head -25"))
        print(host.succeed(f"{run} systemd-analyze critical-chain --no-pager multi-user.target"))


    # Waits, for up to `timeout` s, until the slot's desktop shows a window
    # that xdotool's search `match` finds, searching anew each second: a
    # window can go away while xdotool asks about it, failing the search.
    def wait_for_window(slot, match, timeout):
        host.wait_until_succeeds(f"{slot.desktop} ${xdotool} search --onlyvisible {match}", timeout=timeout)


    # The agent's notification shows on the desktop, sent from outside the
    # session as its tools would, and no service of the session's bus has
    # failed for want of the display.
    def notify(slot):
        host.succeed(f"{slot.desktop} notify-send lexe.cloud 'A notification'")
        wait_for_window(slot, "--class xfce4-notifyd", 30)
        journal = host.succeed(f"{slot.run} journalctl -b --no-pager")
        assert "cannot open display" not in journal


    # The container's firewall, restarted while the desktop runs, rebuilds
    # its rules and opens VNC's port again, by one rule.
    def restart_firewall(slot):
        host.succeed(f"{slot.run} systemctl restart firewall.service")
        host.succeed(f"timeout 30 ${waitPorts} {slot.address} 5901")
        assert vnc_rules(slot) == 1


    # The agent's programs keep a secret in the Secret Service, on the
    # agent's bus, and none is asked for a password: the session's
    # gnome-keyring keeps it in the home's login keyring.
    def keep_secret(slot):
        host.succeed(
            f"{slot.desktop} sh -c"
            " 'printf a-secret | timeout 30 ${secretTool} store --label=tenant-boot test tenant-boot'"
        )
        secret_kept(slot)


    def secret_kept(slot):
        kept = host.succeed(f"{slot.desktop} timeout 30 ${secretTool} lookup test tenant-boot")
        assert kept == "a-secret", kept


    # Brave, opened as a user opens it, by the keyboard's web key, which
    # Xfce maps to its web browser, moves itself into a scope of the agent's
    # user manager, out of the desktop's unit. Its profile says Crashed
    # while it runs, until it quits.
    def open_brave(slot):
        host.succeed(f"{slot.desktop} ${xdotool} key XF86WWW")
        wait_for_window(slot, "--class brave-browser", 120)
        cgroup = host.succeed(f"{slot.run} sh -c 'cat /proc/$(pgrep -o -x brave)/cgroup'").strip()
        assert re.fullmatch(r"0::/user\.slice/.*/user@1000\.service/app\.slice/app-.+\.scope", cgroup), cgroup
        print(f"Brave runs in {cgroup}")
        host.wait_until_succeeds(f"{slot.agent} {brave_exit} | grep -qx Crashed")


    # Brave shows a page of the agent's, opened as a link from another
    # program opens one, and its session names it.
    def open_page(slot):
        host.succeed(f"{slot.agent} sh -c 'echo \"<title>{page_title}</title>\" > {page}'")
        host.succeed(f"{slot.desktop} brave file://{page}")
        wait_for_window(slot, f"--name '{page_title}'", 60)
        host.wait_until_succeeds(f"{slot.agent} sh -c 'grep -aq {page} {brave_profile}/Sessions/*'")


    # Brave, opened again as a user opens it, continues where it left off:
    # it shows the agent's page again. Its profile says it runs, so that the
    # next boot sees how it quit this time.
    def brave_restored(slot):
        host.succeed(f"{slot.desktop} ${xdotool} key XF86WWW")
        wait_for_window(slot, f"--name '{page_title}'", 120)
        host.wait_until_succeeds(f"{slot.agent} {brave_exit} | grep -qx Crashed")


    # Brave quit as a session ends, not as it crashes, when the container
    # last stopped, and the stop killed nothing and crashed nothing.
    def brave_quit(slot):
        exited = host.succeed(f"{slot.agent} {brave_exit}").strip()
        assert exited == "SessionEnded", exited
        journal = host.succeed(f"{slot.run} journalctl -b -1 --no-pager")
        for line in journal.splitlines():
            assert not re.search("SIGKILL|still running after|code=dumped", line), line


    # Two programs of the agent's that ignore SIGTERM, where the desktop's
    # stop looks for its programs: one in the desktop's unit, which it asks
    # with the session's programs, and one in a service of the agent's user
    # manager, which it asks after them.
    def start_stubborn(slot):
        host.succeed(
            f"{slot.run} ${stubbornInDesktop}",
            f"{slot.desktop} systemd-run --user ${stubborn}",
        )
        # Where each runs, once both run `sleep`.
        host.wait_until_succeeds(f"{slot.run} sh -c 'test $(pgrep -c -u agent -f \"sleep infinity\") = 2'")
        pids = host.succeed(f"{slot.run} pgrep -u agent -f 'sleep infinity'").split()
        cgroups = " ".join(f"/proc/{pid}/cgroup" for pid in pids)
        in_unit, in_manager = sorted(host.succeed(f"{slot.run} cat {cgroups}").split())
        assert in_unit == "0::/system.slice/lexe-cloud-desktop.service", in_unit
        assert re.fullmatch(
            r"0::/user\.slice/.*/user@1000\.service/app\.slice/run-.+\.service", in_manager
        ), in_manager


    # The value of `name` in a trace event's fields.
    def field(fields, name):
        match = re.search(rf"\b{name}=(\S+)", fields)
        return match and match.group(1)


    # What the desktop's stop did to each program of its session, from the
    # sampler's samples and the kernel's trace: for each, its pid, comm and
    # cgroup, and when the stop script asked it to stop (`term`), it took
    # that signal (`took`; a fatal SIGTERM is taken as SIGKILL), the script
    # killed it (`kill`) and its last thread exited (`exit`), in s from the
    # script's start; and when the script ended.
    def stop_programs(samples, trace):
        seen = {}
        for line in samples.splitlines():
            _, pid, cgroup, comm = line.split(" ", 3)
            seen[pid] = (comm, cgroup.replace("user.slice/user-1000.slice/", ""))
        # Each as `(s since boot, tid, pid, event, fields)`.
        events = []
        for line in trace.splitlines():
            match = re.fullmatch(r"\s*.*-(\d+)\s+\(\s*([\d-]+)\)\s+\[\d+\]\s+\S+\s+([\d.]+): (\w+): (.*)", line)
            if match:
                tid, pid, t, event, fields = match.groups()
                events.append((float(t), tid, tid if "-" in pid else pid, event, fields))
        script, began, path = next(
            (
                (field(f, "pid"), t, field(f, "filename"))
                for t, _, _, e, f in events
                if e == "sched_process_exec" and field(f, "filename").endswith("-lexe-cloud-desktop-stop")
            ),
            (None, 0, ""),
        )
        assert script, "The trace has no desktop stop script"
        # Its comm, which its turns, its subshells, share.
        turn = path.rsplit("/", 1)[1][:15]

        def since(t):
            return None if t is None else round(t - began, 2)

        programs = []
        for pid, (comm, cgroup) in seen.items():
            if comm == turn:
                continue
            sent = [
                (t, field(f, "sig"))
                for t, _, sender, e, f in events
                if e == "signal_generate" and sender == script and field(f, "pid") == pid
            ]
            term = min((t for t, sig in sent if sig == "15"), default=None)
            kill = min((t for t, sig in sent if sig == "9"), default=None)
            took = min(
                (t for t, _, p, e, _ in events if e == "signal_deliver" and p == pid and term and t >= term),
                default=None,
            )
            exits = [(t, tid) for t, tid, p, e, _ in events if e == "sched_process_exit" and p == pid]
            # Its last thread's exit, once its main thread has exited too.
            exited = max(t for t, _ in exits) if any(tid == pid for _, tid in exits) else None
            programs.append(
                dict(
                    pid=pid,
                    comm=comm,
                    cgroup=cgroup,
                    term=since(term),
                    took=since(took),
                    kill=since(kill),
                    exit=since(exited),
                )
            )
        ended = max(t for t, tid, _, e, _ in events if e == "sched_process_exit" and tid == script)
        return programs, since(ended)


    # Stops it within its unit's TimeoutStopSec, 17 s, and so without
    # killing it, as hostd does as the container sleeps, and closes its
    # volumes. With programs that ignore SIGTERM (`stubborn`), the desktop's
    # stop kills the session's 5 to 10 s after it began, as the boot's
    # journal says: 5 s after its script starts, which can be 2.5 s late on
    # a VM without KVM; and the user manager's services 2 s after that.
    # With `xfconfd_stopped`, it first stops the agent's xfconfd, which
    # keeps Xfce's settings: the desktop's panel, asking it as it exits
    # whether its settings are locked, starts it again, as the test checks,
    # and the stop must leave it to answer.
    #
    # Prints the program of the session, and the service of the user
    # manager, that the desktop's stop waited for longest. Without
    # `stubborn`, fails if the stop killed any program, naming each, after
    # printing what the stop did to each and what the session's programs
    # still running 4.5 s into its script were doing.
    def sleep(n, slot, stubborn=False, xfconfd_stopped=False):
        host.succeed(
            "${traceStart}",
            "systemd-run --collect --unit=lexe-cloud-sample-desktop"
            f" -p StandardOutput=truncate:/run/samples-{n} ${sampler} {slot.name}",
            "systemd-run --collect --unit=lexe-cloud-stuck-programs"
            f" -p StandardOutput=truncate:/run/stuck-{n} ${stuck} {slot.name}",
        )
        if xfconfd_stopped:
            host.succeed(f"{slot.desktop} systemctl --user stop xfconfd.service")
        stopped = timed(f"systemctl stop {slot.unit}")
        print(f"boot {n}: stop {stopped} ms")
        result = host.succeed(f"systemctl show -P Result {slot.unit}").strip()
        assert result == "success", f"{slot.unit} stopped with {result}"

        for unit in ["lexe-cloud-sample-desktop", "lexe-cloud-stuck-programs"]:
            host.wait_until_fails(f"systemctl is-active --quiet {unit}")
        trace = host.succeed("echo 0 > /sys/kernel/tracing/tracing_on && cat /sys/kernel/tracing/trace")
        programs, ended = stop_programs(host.succeed(f"cat /run/samples-{n}"), trace)

        def named(p):
            return f"{p['comm']} ({p['pid']}, {p['cgroup']}), asked at {p['term']} s, exited at {p['exit']} s"

        def last(ps):
            return named(max(ps, key=lambda p: p["exit"] or 0))

        # The session's programs, which the stop asks first, and the user
        # manager's services, which it asks once those are gone.
        asked = [p for p in programs if p["term"] is not None]
        services = [p for p in asked if p["cgroup"].startswith("user@") and p["cgroup"].endswith(".service")]
        session = [p for p in asked if p not in services]
        assert session, "The desktop's stop asked no program of the session"
        assert services, "The desktop's stop asked no service of the user manager"
        print(
            f"boot {n}: the desktop's stop, in s from its script's start:"
            f" of the session's {len(session)} programs, the last to exit: {last(session)};"
            f" of the user manager's {len(services)} services, asked from"
            f" {min(p['term'] for p in services)} s, the last to exit: {last(services)};"
            f" its script ended at {ended} s"
        )
        killed = [p for p in programs if p["kill"] is not None]
        if killed and not stubborn:
            print("pid comm cgroup term took kill exit, in s from the stop script's start:")
            for p in programs:
                print(*p.values())
            print(host.succeed(f"cat /run/stuck-{n}"))
        assert stubborn or not killed, f"The desktop's stop killed {', '.join(map(named, killed))}"
        if xfconfd_stopped:
            assert any(p["comm"] == "xfconfd" for p in services), "Nothing started xfconfd again"
        if stubborn:
            journal = host.succeed(
                f"journalctl -D {slot.root}/var/log/journal --boot=-0 --no-pager -o short-monotonic"
                " --grep 'lexe.cloud desktop|Killing the|status=9/KILL'"
            )
            print(journal)

            # The time of the first line with `message`, in s since the boot.
            def at(message):
                line = next((line for line in journal.splitlines() if message in line), None)
                assert line, f"Not in the journal: {message}"
                return float(line[1 : line.index("]")])

            first = at("Killing the session's programs still running after 5 s")
            second = at("Killing the user manager's services still running 2 s after the session")
            killed = first - at("Stopping lexe.cloud desktop")
            print(
                f"boot {n}: killed the session's programs {killed:.2f} s into the desktop's stop,"
                f" and the user manager's services {second - first:.2f} s after"
            )
            assert 5 <= killed < 10, killed
            assert 2 <= second - first < 4, second - first
            # The user manager saw its program killed.
            assert "status=9/KILL" in journal
        slot.close()


    host.wait_for_unit("multi-user.target")
    host.succeed("mkdir -p /var/lib/test")
    slot1 = Slot("slot1", "10.231.2.2")
    slot2 = Slot("slot2", "10.231.3.2")

    with subtest("a container boots on new volumes"):
        boot(1, slot1)
        notify(slot1)
        open_brave(slot1)
        open_page(slot1)

    with subtest("its VNC port answers again once its firewall restarts"):
        restart_firewall(slot1)

    with subtest("the agent keeps a secret in the Secret Service"):
        keep_secret(slot1)

    with subtest("it stops with its xfconfd stopped first"):
        sleep(1, slot1, xfconfd_stopped=True)

    with subtest("it boots again on the same volumes, its home grown, Brave's lock naming another machine, the secret kept"):
        # The home's file grows while closed, as a data disk grows while
        # detached, and LUKS2's data segment, dynamic, ends at its new end.
        host.succeed("truncate -s 12G /var/lib/test/home.img")
        dump = host.succeed("cryptsetup luksDump /var/lib/test/home.img")
        assert "length: (whole device)" in dump, dump
        boot(2, slot1, brave_elsewhere=True)
        host.succeed("grep -qx 'grew from 8176 to 12272 MiB' /run/lexe-cloud-grow-home-slot1")
        brave_quit(slot1)
        brave_restored(slot1)
        secret_kept(slot1)
        sleep(2, slot1)

    with subtest("and in a slot with another uid base, with programs that ignore SIGTERM"):
        boot(3, slot2)
        host.succeed("grep -qx 'fills 12272 MiB' /run/lexe-cloud-grow-home-slot2")
        brave_quit(slot2)
        start_stubborn(slot2)
        sleep(3, slot2, stubborn=True)
  '';
}
