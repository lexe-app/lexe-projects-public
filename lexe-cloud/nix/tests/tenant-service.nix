# Two container slots' and two service-only slots' instances of a container
# service at once, on a VM: each runs as a user of its own, in a PID namespace
# of its own, and neither of a pair sees, reads, signals or reaches the other.
# A container slot's instance reaches its own container, a service-only slot's
# none. hostd is a stand-in; the test writes each instance's files where hostd
# does, and starts it as hostd does.
{ hostModule }:
{ pkgs, ... }:
let
  # Slot1's container, as the instances reach it: a stand-in listener at its
  # address, which the test puts on the host's loopback.
  container = "10.231.2.2";
  # The proxies' stand-in, at lexebot.nix's address and port.
  proxy = "127.0.0.1";

  # Reports, from inside its unit, what it can do to its peer: the other
  # slot's instance of its pair, whose host PID and slot are its config. It
  # first makes a System V segment and an abstract socket of its own, named
  # after its slot, for its peer to try. Then it waits, or, with `hog` in its
  # config, takes more memory than its unit may.
  checker = pkgs.writeScript "lexe-cloud-service-checker" ''
    #!${pkgs.python3}/bin/python3 -u
    import ctypes, errno, json, os, signal, socket, sys, time, zlib

    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    credentials = os.environ["CREDENTIALS_DIRECTORY"]
    with open(f"{credentials}/config") as f:
        config = json.load(f)
    peer, peer_slot = config["peer_pid"], config["peer_slot"]
    slot = os.environ["LEXE_CLOUD_SLOT"]
    peer_credentials = (
        f"/run/credentials/lexe-cloud-service-sample@{peer_slot}.service"
    )
    peer_cgroup = (
        "/sys/fs/cgroup/system.slice/"
        "system-lexe\\x2dcloud\\x2dservice\\x2dsample.slice/"
        f"lexe-cloud-service-sample@{peer_slot}.service"
    )

    libc = ctypes.CDLL(None, use_errno=True)
    libc.shmget.argtypes = [ctypes.c_int, ctypes.c_size_t, ctypes.c_int]
    libc.shmat.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_int]
    libc.shmat.restype = ctypes.c_void_p
    IPC_CREAT = 0o1000

    def report(name, value):
        print(f"{name} {value}")

    # "yes" if `f` succeeds, or else the error's name, or "timeout": a
    # cgroup's filter drops a connection's packets, which time out.
    def outcome(f):
        try:
            f()
            return "yes"
        except TimeoutError:
            return "timeout"
        except OSError as e:
            return errno.errorcode.get(e.errno, str(e.errno))

    def read(path):
        with open(path, "rb") as f:
            f.read()

    # A slot's segment's key. Ids count from 0 in each IPC namespace, so
    # only a key names the peer's.
    def key(slot):
        return zlib.crc32(slot.encode()) & 0x7FFFFFFF

    def attach(slot):
        shmid = libc.shmget(key(slot), 0, 0)
        if shmid < 0:
            raise OSError(ctypes.get_errno(), "shmget")
        if libc.shmat(shmid, None, 0) in (None, ctypes.c_void_p(-1).value):
            raise OSError(ctypes.get_errno(), "shmat")

    def bind(kind, port):
        with socket.socket(socket.AF_INET, kind) as s:
            s.bind(("127.0.0.1", port))

    def listen_unbound():
        with socket.socket() as s:
            s.listen()

    def connect(address, port):
        with socket.create_connection((address, port), timeout=3):
            pass

    def connect_abstract(name):
        with socket.socket(socket.AF_UNIX) as s:
            s.connect(b"\0" + name.encode())

    # Its own segment, open to all, and abstract socket, for its peer.
    assert libc.shmget(key(slot), 4096, IPC_CREAT | 0o666) >= 0, ctypes.get_errno()
    abstract = socket.socket(socket.AF_UNIX)
    abstract.bind(b"\0lexe-cloud-test-" + slot.encode())
    abstract.listen()

    report("uid", os.getuid())
    report("pid", os.getpid())
    report("tenant addr", os.environ.get("LEXE_CLOUD_TENANT_ADDR", "none"))
    report("tenant id", os.environ["LEXE_CLOUD_TENANT_ID"])
    report("reads own secret", outcome(lambda: read(f"{credentials}/secret")))
    report("sees peer", "yes" if os.path.exists(f"/proc/{peer}") else "no")
    report("reads peer environ", outcome(lambda: read(f"/proc/{peer}/environ")))
    report(
        "reads peer secret",
        outcome(lambda: read(f"/proc/{peer}/root{peer_credentials}/secret")),
    )
    report(
        "reads peer secret at its path",
        outcome(lambda: read(f"{peer_credentials}/secret")),
    )
    report("signals peer", outcome(lambda: os.kill(peer, 0)))
    report("sees peer cgroup", "yes" if os.path.exists(peer_cgroup) else "no")
    report("attaches peer segment", outcome(lambda: attach(peer_slot)))
    report(
        "reaches peer abstract socket",
        outcome(lambda: connect_abstract(f"lexe-cloud-test-{peer_slot}")),
    )
    report("binds tcp port", outcome(lambda: bind(socket.SOCK_STREAM, 8080)))
    report("binds udp port", outcome(lambda: bind(socket.SOCK_DGRAM, 8080)))
    report("binds tcp port 0", outcome(lambda: bind(socket.SOCK_STREAM, 0)))
    report("binds udp port 0", outcome(lambda: bind(socket.SOCK_DGRAM, 0)))
    # Recorded, not checked: the accepted risk of a shared network
    # namespace (HOST.md, "Container services").
    report("listens unbound", outcome(listen_unbound))
    report("reads the host's connections", outcome(lambda: read("/proc/self/net/tcp")))
    report("reaches proxy", outcome(lambda: connect("${proxy}", 7445)))
    report("reaches slot1's container", outcome(lambda: connect("${container}", 3300)))
    print("checked")

    if config.get("hog"):
        hog = b"x" * (256 << 20)
    while True:
        time.sleep(3600)
  '';
in
{
  name = "lexe-cloud-tenant-service";
  # The host the flake is checked on is a VM itself, without KVM, so QEMU
  # emulates.
  requiredFeatures.kvm = false;

  nodes.host = {
    imports = [ hostModule ];
    lexe-cloud.tenantSlots = {
      slot1.uidBase = 131072;
      slot2.uidBase = 196608;
    };
    lexe-cloud.serviceOnlySlots = 2;
    lexe-cloud.tenantServices.sample = {
      command = "${checker}";
      serviceOnly = true;
      # Little enough that a hog meets it on the VM's memory.
      memory = "64M";
    };
    # As on a host, where a unit past its memory has its own process killed:
    # the test driver's default, 2, panics the kernel instead.
    boot.kernel.sysctl."vm.panic_on_oom" = 0;
    # The proxies' address, as lexebot.nix allows lexe-bot's instances.
    systemd.services."lexe-cloud-service-sample@".serviceConfig.IPAddressAllow = [ "${proxy}/32" ];
    # hostd's stand-in, to which the services are bound.
    systemd.services.lexe-cloud-hostd = {
      wantedBy = [ "multi-user.target" ];
      serviceConfig.ExecStart = "${pkgs.coreutils}/bin/sleep infinity";
    };
    system.stateVersion = "26.05";
  };

  testScript = ''
    import json

    unit = "lexe-cloud-service-sample@{}".format


    def show(slot, prop):
        return host.succeed(f"systemctl show -p {prop} --value {unit(slot)}").strip()


    # Writes the slot's files as hostd does, (re)starts its instance, and
    # returns what it reported.
    def start(slot, peer_slot, hog=False):
        files = f"/run/lexe-cloud/services/{slot}/sample"
        peer_pid = int(show(peer_slot, "MainPID"))
        config = json.dumps({"peer_pid": peer_pid, "peer_slot": peer_slot, "hog": hog})
        host.succeed(
            f"install -d -m 700 {files}",
            f"printf %s {'ab' * 32} > {files}/secret",
            f"printf %s '{config}' > {files}/config",
            f"echo LEXE_CLOUD_TENANT_ID={'0' * 31}{slot[-1]} > {files}/env",
            f"chmod 600 {files}/*",
            f"systemctl restart {unit(slot)}",
        )
        invocation = show(slot, "InvocationID")
        journal = f"journalctl _SYSTEMD_INVOCATION_ID={invocation} -o cat"
        host.wait_until_succeeds(f"{journal} | grep -qx checked")
        lines = host.succeed(journal).splitlines()
        report = dict(line.rsplit(" ", 1) for line in lines if " " in line)
        print(slot, json.dumps(report, indent=2))
        return report


    # Each instance of a pair checks the other while both run: `a` the
    # running `b`, then `b`, started again, the running `a`.
    def pair(a, b):
        start(b, a)
        return start(a, b), start(b, a)


    host.wait_for_unit("lexe-cloud-hostd.service")
    # The stand-ins of slot1's container and of the proxies.
    python = "${pkgs.python3}/bin/python3 -m http.server"
    host.succeed(
        "ip addr add ${container}/32 dev lo",
        f"systemd-run --unit stand-in-container {python} --bind ${container} 3300",
        f"systemd-run --unit stand-in-proxy {python} --bind ${proxy} 7445",
    )
    host.wait_for_open_port(3300, "${container}")
    host.wait_for_open_port(7445, "${proxy}")

    slot1, slot2 = pair("slot1", "slot2")
    service1, service2 = pair("service1", "service2")
    reports = {"slot1": slot1, "slot2": slot2, "service1": service1, "service2": service2}

    with subtest("each instance has a user of its own"):
        for slot in reports:
            assert show(slot, "User") == f"lexe-sample_{slot}"
        uids = {report["uid"] for report in reports.values()}
        assert len(uids) == 4, reports

    with subtest("each is PID 1 of its own namespace"):
        for report in reports.values():
            assert report["pid"] == "1", reports

    with subtest("neither of a pair sees, reads, signals or reaches the other"):
        for slot, report in reports.items():
            assert report["reads own secret"] == "yes", (slot, report)
            for check in (
                "sees peer",
                "reads peer environ",
                "reads peer secret",
                "reads peer secret at its path",
                "signals peer",
                "sees peer cgroup",
                "attaches peer segment",
                "reaches peer abstract socket",
            ):
                assert report[check] != "yes", (slot, check, report)
            # Landlock's scope, not a missing socket.
            assert report["reaches peer abstract socket"] == "EPERM", (slot, report)

    with subtest("none binds an IP port, nor one the kernel picks"):
        for slot, report in reports.items():
            for check in ("binds tcp port", "binds udp port", "binds tcp port 0", "binds udp port 0"):
                assert report[check] == "EPERM", (slot, check, report)

    with subtest("each reaches the proxies, and only slot1's its container"):
        for slot, report in reports.items():
            assert report["reaches proxy"] == "yes", (slot, report)
            expected = "yes" if slot == "slot1" else "timeout"
            assert report["reaches slot1's container"] == expected, (slot, report)

    with subtest("a service-only slot's instance has no container"):
        assert slot1["tenant addr"] == "${container}", slot1
        assert slot2["tenant addr"] == "10.231.3.2", slot2
        for slot in ("service1", "service2"):
            assert reports[slot]["tenant addr"] == "none", reports[slot]
            assert reports[slot]["tenant id"] == f"{'0' * 31}{slot[-1]}"

    with subtest("nor as its uid outside its namespaces"):
        uid1 = slot1["uid"]
        pid2 = show("slot2", "MainPID")
        as_uid1 = f"setpriv --reuid={uid1} --regid={uid1} --clear-groups"
        host.fail(f"{as_uid1} cat /proc/{pid2}/environ")
        host.fail(f"{as_uid1} cat /run/credentials/{unit('slot2')}.service/secret")
        host.fail(f"{as_uid1} kill -0 {pid2}")

    with subtest("past its memory, only the instance is killed"):
        others = {slot: show(slot, "MainPID") for slot in ("slot1", "slot2", "service2")}
        start("service1", "service2", hog=True)
        host.wait_until_succeeds(
            f"journalctl -u {unit('service1')} -o cat | grep -qF \"Failed with result 'oom-kill'\""
        )
        for slot, pid in others.items():
            host.succeed(f"systemctl is-active {unit(slot)}")
            assert show(slot, "MainPID") == pid, (slot, pid)
  '';
}
