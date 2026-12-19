# What listens on a host, and who reaches it and a container's tool server, on
# a VM of the image's modules. Each container is a network
# namespace behind its slot's veth, as the host names them (`ve-<slot>`), so
# the host's rules apply to it as to a container; a third namespace,
# `outside`, is the internet. Each serves port 3300, as `lexebot computer`
# does. `outside` also holds the cloud's endpoints and a VNet neighbour, as
# `tenant-egress.nix`'s outside machine does. The `lexe-bot` service's unit
# runs a probe in place of `lexebot run` (in slot2, a stand-in for its
# restart reset), and the proxies' units a listener on their own addresses,
# as the proxies need their enclaves: the units' confinement is unchanged.
# hostd runs as on a host, with no vTPM to serve evidence from. An empty
# slot's container address is refused at once, and to a container, as a running
# container's. And a home's restart reset reaches systemd from inside its unit.
# A home awake without its desktop, `lexe-bot` in a service-only slot, reaches
# what a container slot's does, but no container.
{ hostModules }:
{ lib, pkgs, ... }:
let
  # Tries to connect to each `<address> <port>` of its config's `targets`,
  # from inside its unit, and reports `<address>:<port> yes|no`; then GETs
  # each URL of its `answers`, and reports `<url> yes|no`.
  probe = pkgs.writeShellScript "lexe-cloud-probe" ''
    config=$CREDENTIALS_DIRECTORY/config
    ${pkgs.jq}/bin/jq -r '.targets[]' "$config" |
      while read -r address port; do
        if ${pkgs.coreutils}/bin/timeout 3 ${pkgs.bash}/bin/bash \
          -c "exec 3<>/dev/tcp/$address/$port" 2>/dev/null; then
          echo "$address:$port yes"
        else
          echo "$address:$port no"
        fi
      done
    ${pkgs.jq}/bin/jq -r '.answers[]?' "$config" |
      while read -r url; do
        if ${pkgs.curl}/bin/curl -sk -m 3 -o /dev/null "$url"; then
          echo "$url yes"
        else
          echo "$url no"
        fi
      done
    echo probed
    exec sleep infinity
  '';
  # In place of `lexebot run` in slot2: lists what of `/run` its unit sees,
  # then resets its restart counter as `lexebot run` does, from the unit's
  # main process, and fails.
  resetter = pkgs.writeShellScript "lexe-cloud-resetter" ''
    find /run -mindepth 1 -maxdepth 2 -printf 'sees %p\n'
    # systemd takes a reset only once it has seen the unit start running.
    sleep 1
    exec systemd-notify --exec -- RESTART_RESET=1 ';' false
  '';
  # Connects to `<address> <port>`, giving up after 1 s, and reports how it
  # ended and in how long: `connected|timeout|<errno name> <ms>`.
  connect = pkgs.writeScript "lexe-cloud-connect" ''
    #!${pkgs.python3}/bin/python3
    import errno, socket, sys, time
    s = socket.socket()
    s.settimeout(1)
    began = time.monotonic()
    try:
        s.connect((sys.argv[1], int(sys.argv[2])))
        ended = "connected"
    except TimeoutError:
        ended = "timeout"
    except OSError as e:
        ended = errno.errorcode[e.errno]
    print(ended, int((time.monotonic() - began) * 1000))
  '';
  listener =
    address: port: "${pkgs.python3}/bin/python3 -m http.server ${toString port} --bind ${address}";
  # The real proxy verifies the provider's enclave before it listens, seconds
  # after it starts; this one listens 3 s after. socat, as Python takes
  # long enough to start on an emulated VM to near the 30 s its unit waits.
  slowProxy = pkgs.writeShellScript "lexe-cloud-slow-proxy" ''
    ${pkgs.coreutils}/bin/sleep 3
    exec ${pkgs.socat}/bin/socat TCP-LISTEN:7445,bind=127.0.0.1,reuseaddr,fork /dev/null
  '';
in
{
  name = "lexe-cloud-lexebot-network";
  # As `tenant-service.nix`: the checking host has no KVM.
  requiredFeatures.kvm = false;
  # The image's modules set its `nixpkgs.pkgs`.
  node.pkgsReadOnly = false;

  nodes.host = {
    imports = hostModules;
    lexe-cloud.tenantServices.lexe-bot.command = lib.mkForce "${probe}";
    lexe-cloud.tenantServices.sample.command = "${probe}";
    systemd.services."lexe-cloud-service-lexe-bot@slot2".serviceConfig.ExecStart = [
      ""
      "${resetter}"
    ];
    # On Azure, hostd reads its control token from the VM's user data.
    lexe-cloud.hostd.controlTokenFile = "/var/lib/lexe-cloud/control-token";
    systemd.services.lexe-bot-provider-proxy.serviceConfig.ExecStart = lib.mkForce "${slowProxy}";
    systemd.services.lexe-bot-search-proxy.serviceConfig.ExecStart = lib.mkForce (
      listener "127.0.0.1" 7446
    );
    environment.systemPackages = [
      pkgs.curl
      pkgs.python3
    ];
  };

  testScript = ''
    import json
    import re

    tools = 3300
    hostd = ("127.0.0.1", 7443)
    hostd_health = "https://127.0.0.1:7443/health"
    proxy = ("127.0.0.1", 7445)
    search = ("127.0.0.1", 7446)
    search_page = "http://127.0.0.1:7446/"
    stub = ("127.0.0.53", 53)
    # The metadata service, the wire server and a VNet neighbour, held by
    # `outside`, with the ports `egress-probes.sh` probes them on.
    cloud = [
        ("169.254.169.254", 80),
        ("168.63.129.16", 80),
        ("168.63.129.16", 32526),
        ("10.4.0.4", 22022),
    ]
    # A site on the internet, in `outside`.
    internet = ("192.0.2.2", 80)
    connect = "${connect}"
    tenants = {"slot1": "10.231.2", "slot2": "10.231.3"}


    # Each side's address is a /32 with a route to the other's, as
    # nixos-containers addresses a container's veth.
    def netns(name, host_address, address, route):
        gateway, veth = host_address
        host.succeed(
            f"ip netns add {name}",
            f"ip link add {veth} type veth peer name eth0 netns {name}",
            f"ip link set {veth} up",
            f"ip addr add {gateway} dev {veth}",
            f"ip route add {address} dev {veth}",
            f"ip -n {name} link set eth0 up",
            f"ip -n {name} link set lo up",
            f"ip -n {name} addr add {address} dev eth0",
            f"ip -n {name} route add {gateway} dev eth0",
            f"ip -n {name} route add {route} via {gateway}",
        )
        host.execute(
            f"ip netns exec {name} python3 -m http.server {tools} --bind 0.0.0.0"
            " >/dev/null 2>&1 &"
        )
        host.wait_until_succeeds(
            f"ip netns exec {name} bash -c 'exec 3<>/dev/tcp/127.0.0.1/{tools}'"
        )


    def reaches(name, address, port):
        return host.execute(
            f"ip netns exec {name} timeout 3 bash -c 'exec 3<>/dev/tcp/{address}/{port}'"
        )[0] == 0


    # Writes the instance's files as hostd does, (re)starts it, and returns
    # its unit.
    def start(service, slot, config):
        unit = f"lexe-cloud-service-{service}@{slot}"
        files = f"/run/lexe-cloud/services/{slot}/{service}"
        host.succeed(
            f"install -d -m 700 {files}",
            f"printf %s {'ab' * 32} > {files}/secret",
            f"printf %s '{json.dumps(config)}' > {files}/config",
            f"echo LEXE_CLOUD_TENANT_ID={'0' * 32} > {files}/env",
            f"chmod 600 {files}/*",
            f"systemctl restart {unit}",
        )
        return unit


    # Starts the instance, and returns what it reached, and which URLs of
    # `answers` answered it.
    def probe(service, slot, targets, answers=()):
        config = {"targets": [f"{a} {p}" for a, p in targets], "answers": answers}
        unit = start(service, slot, config)
        invocation = host.succeed(
            f"systemctl show -p InvocationID --value {unit}"
        ).strip()
        journal = f"journalctl _SYSTEMD_INVOCATION_ID={invocation} -o cat"
        host.wait_until_succeeds(f"{journal} | grep -qx probed")
        lines = host.succeed(journal).splitlines()
        return dict(line.rsplit(" ", 1) for line in lines if " " in line)


    host.wait_for_unit("lexe-cloud-hostd.service")
    host.wait_for_unit("lexe-bot-provider-proxy.service")
    host.wait_for_unit("lexe-bot-search-proxy.service")
    host.wait_for_unit("systemd-resolved.service")
    for address, port in [hostd, search]:
        host.wait_until_succeeds(f"bash -c 'exec 3<>/dev/tcp/{address}/{port}'")

    with subtest("the proxy counts as started once it listens"):
        host.succeed(f"bash -c 'exec 3<>/dev/tcp/{proxy[0]}/{proxy[1]}'")
        # Its unit's wait, under the unit's confinement, saw the port open,
        # rather than giving up after 30 s.
        host.fail(
            "journalctl -u lexe-bot-provider-proxy.service -o cat"
            " | grep -q 'Not listening'"
        )

    for slot, net in tenants.items():
        netns(slot, (f"{net}.1", f"ve-{slot}"), f"{net}.2", "default")
    netns("outside", ("192.0.2.1", "ext0"), "192.0.2.2", "10.231.0.0/16")
    for address in {address for address, _ in cloud}:
        host.succeed(
            f"ip -n outside addr add {address}/32 dev lo",
            f"ip route add {address} via 192.0.2.2 dev ext0",
        )
    for port in {port for _, port in cloud}:
        host.execute(
            f"ip netns exec outside python3 -m http.server {port} --bind 0.0.0.0"
            " >/dev/null 2>&1 &"
        )
    for address, port in cloud:
        host.wait_until_succeeds(f"bash -c 'exec 3<>/dev/tcp/{address}/{port}'")

    own, other = f"{tenants['slot1']}.2", f"{tenants['slot2']}.2"
    gateway = (f"{tenants['slot1']}.1", 53)
    targets = [(own, tools), (other, tools), proxy, search, hostd, stub, gateway, internet, *cloud]
    lexe_bot = probe("lexe-bot", "slot1", targets, [hostd_health, search_page])
    sample = probe("sample", "slot1", [(own, tools), proxy, search, hostd])
    alone = probe("lexe-bot", "service1", targets, [hostd_health, search_page])

    with subtest("what listens on the host is hostd, the proxies and DNS"):
        # The host's network namespace; containers' are their own. Who
        # reaches each is below.
        sockets = host.succeed("ss -Hltn | awk '{print $4}'").split()
        # resolved binds its own stub to the loopback device.
        listening = {re.sub(r"%\w+:", ":", s) for s in sockets}
        dns = {f"10.231.{n}.1:53" for n in range(2, 6)}
        dns |= {"127.0.0.53:53", "127.0.0.54:53"}
        assert listening == {
            "0.0.0.0:7443",
            "127.0.0.1:7445",
            "127.0.0.1:7446",
            *dns,
        }, listening

    with subtest("a container's lexe-bot service reaches its own tool server"):
        assert lexe_bot[f"{own}:{tools}"] == "yes", lexe_bot

    with subtest("and not another container's"):
        assert lexe_bot[f"{other}:{tools}"] == "no", lexe_bot

    with subtest("nor does another container"):
        assert not reaches("slot2", own, tools)

    with subtest("nor the internet"):
        assert not reaches("outside", own, tools)

    with subtest("the lexe-bot service reaches the proxies, and the internet"):
        assert lexe_bot["127.0.0.1:7445"] == "yes", lexe_bot
        assert lexe_bot["127.0.0.1:7446"] == "yes", lexe_bot
        assert lexe_bot["192.0.2.2:80"] == "yes", lexe_bot

    with subtest("and no DNS listener, at the loopback or a gateway"):
        assert lexe_bot["127.0.0.53:53"] == "no", lexe_bot
        assert lexe_bot[f"{gateway[0]}:53"] == "no", lexe_bot

    with subtest("nor the cloud's endpoints, nor a VNet neighbour, which the host reaches"):
        for address, port in cloud:
            assert lexe_bot[f"{address}:{port}"] == "no", lexe_bot

    with subtest("it connects to hostd's port, and hostd drops it unanswered"):
        # Its filter names addresses, not ports, and hostd drops every
        # loopback peer as it accepts it, before TLS.
        assert lexe_bot["127.0.0.1:7443"] == "yes", lexe_bot
        assert lexe_bot[hostd_health] == "no", lexe_bot
        # The search proxy's stand-in answers the same probe.
        assert lexe_bot[search_page] == "yes", lexe_bot

    with subtest("as it does the host's own, and answers the host's other addresses"):
        health = "curl -sfk -m 5 https://{}:7443/health"
        host.fail(health.format("127.0.0.1"))
        host.succeed(health.format("192.0.2.1"))
        # And the internet's.
        host.succeed("ip netns exec outside " + health.format("192.0.2.1"))

    with subtest("another container service reaches no loopback listener"):
        assert sample["127.0.0.1:7445"] == "no", sample
        assert sample["127.0.0.1:7446"] == "no", sample
        assert sample["127.0.0.1:7443"] == "no", sample
        assert sample[f"{own}:{tools}"] == "yes", sample

    with subtest("a home without its desktop reaches what a container's does"):
        # But no container: slot1's, which slot1's reaches, it doesn't.
        for target in targets:
            key = "{}:{}".format(*target)
            expected = "no" if target == (own, tools) else lexe_bot[key]
            assert alone[key] == expected, (key, alone)
        assert alone[hostd_health] == "no", alone
        assert alone[search_page] == "yes", alone

    with subtest("nor does a container, which reaches no host port"):
        assert not reaches("slot1", gateway[0], 7445)
        assert not reaches("slot1", gateway[0], 7446)
        assert not reaches("slot1", gateway[0], 7443)
        assert not reaches("slot1", "127.0.0.1", 7445)

    with subtest("a home started with the proxy reaches it on its first try"):
        host.succeed("systemctl restart --no-block lexe-bot-provider-proxy.service")
        first = probe("lexe-bot", "slot1", [proxy])
        assert first["127.0.0.1:7445"] == "yes", first

    with subtest("a home's restart reset reaches systemd"):
        # The stand-in resets its counter, then fails: the counter stays at 1
        # if systemd takes the reset, and climbs past it if not.
        unit = start("lexe-bot", "slot2", {})
        journal = f"journalctl -u {unit} -o cat"
        host.wait_until_succeeds(
            f"{journal} | grep -qF 'resetting restart counter from 1.'"
            f" || test $(systemctl show -p NRestarts --value {unit}) -ge 2",
            timeout=120,
        )
        host.succeed(f"systemctl stop {unit}")
        output = host.succeed(journal)
        assert "resetting restart counter from 1." in output, output

    with subtest("through the one host socket it sees but nscd's"):
        lines = output.splitlines()
        seen = {line.removeprefix("sees ") for line in lines if line.startswith("sees ")}
        assert seen == {
            "/run/credentials",
            f"/run/credentials/{unit}.service",
            "/run/nscd",
            "/run/nscd/socket",
            "/run/systemd",
            "/run/systemd/notify",
        }, seen

    # A slot without a container, until the last subtest starts one.
    slot, net = "slot3", "10.231.4"
    address = f"{net}.2"

    with subtest("an empty slot's container address is unreachable, at once"):
        route = host.succeed(f"ip route get {address} 2>&1 || true")
        assert "No route to host" in route, route
        ended, ms = host.succeed(f"{connect} {address} {tools}").split()
        assert ended == "EHOSTUNREACH" and int(ms) < 100, (ended, ms)

    with subtest("and to a container, as a running container's"):
        def ends(to):
            command = f"ip netns exec slot1 {connect} {to} {tools}"
            return host.succeed(command).split()[0]

        assert ends(address) == ends(other) == "timeout"

    with subtest("once its container runs, its own route outranks it"):
        netns(slot, (f"{net}.1", f"ve-{slot}"), address, "default")
        route = host.succeed(f"ip route get {address}")
        assert f"dev ve-{slot} " in route, route
        reached = probe("lexe-bot", slot, [(address, tools)])
        assert reached[f"{address}:{tools}"] == "yes", reached
  '';
}
