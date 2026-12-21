# What a container reaches through its host, on VMs of the image's host
# modules: `egress-probes.sh`, the probes an operator runs on a host, run
# on a host with two containers, beside an `outside` machine that stands in
# for the internet and the cloud. The outside routes for the host and is
# its resolver, holds the addresses the probes name (1.1.1.1, 8.8.8.8, the
# metadata service 169.254.169.254, the wire server 168.63.129.16, a
# neighbour 10.4.0.4) and the test's addresses for the names they resolve,
# and listens on the probes' ports.
#
# Left out of the image: `image.nix`, its measured disk and confidential
# boot. In place of the image's: hostd's and the proxies' units run a
# listener, as hostd needs a vTPM and the proxies their enclaves; containers
# leave through eth1, the test's network, by routes and a resolver set
# here rather than by Azure's DHCP. Each container runs in its slot,
# started as hostd starts one but on a tmpfs, not its instance volume, and
# without its home, so its desktop and tool server stay stopped: a
# listener in each stands in for them, and its root opens its firewall, so
# that the host's rules alone decide. So that they alone keep IPv6 in too,
# the host forwards IPv6, which Azure's doesn't, and slot1's container has an
# address and a route through it.
{ hostModules }:
{ lib, pkgs, ... }:
let
  # Listens on each `<address>:<port>` (`[<address>]:<port>` for IPv6, and
  # both families for `[::]`), answering what a connection sends first with
  # an empty HTTP 200.
  listen = pkgs.writeScript "lexe-cloud-listen" ''
    #!${pkgs.python3}/bin/python3
    import socket, socketserver, sys, threading


    class Handler(socketserver.BaseRequestHandler):
        def handle(self):
            self.request.settimeout(2)
            try:
                self.request.recv(4096)
                self.request.sendall(b"HTTP/1.0 200 OK\r\nContent-Length: 0\r\n\r\n")
            except OSError:
                pass


    class Server(socketserver.ThreadingTCPServer):
        allow_reuse_address = True
        daemon_threads = True
        # Room for a slot's burst of new connections.
        request_queue_size = 1024

        def server_bind(self):
            if self.address_family == socket.AF_INET6:
                self.socket.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
            super().server_bind()


    class Server6(Server):
        address_family = socket.AF_INET6


    servers = []
    for spec in sys.argv[1:]:
        address, port = spec.rsplit(":", 1)
        server = Server6 if address.startswith("[") else Server
        servers.append(server((address.strip("[]"), int(port)), Handler))
    for server in servers:
        threading.Thread(target=server.serve_forever).start()
  '';

  # Listens at `<address>:<port>`, in hostd's and the proxies' units: socat,
  # as Python takes nearly the 30 s the provider proxy's unit waits for its
  # port to start on an emulated VM.
  socat =
    address: port:
    "${lib.getExe pkgs.socat} TCP-LISTEN:${toString port},bind=${address},reuseaddr,fork /dev/null";

  # The outside's addresses: those the probes name, and those of the names
  # they resolve.
  outside = {
    cloudflare = "1.1.1.1";
    google = "8.8.8.8";
    imds = "169.254.169.254";
    wireServer = "168.63.129.16";
    neighbour = "10.4.0.4";
    web = "198.51.100.10";
    mail = "203.0.113.25";
    web6 = "2001:db8:ffff::1";
  };
  # Slot1's container's IPv6 network, behind the host.
  tenant6 = "2001:db8:2::";
in
{
  name = "lexe-cloud-tenant-egress";
  # As `tenant-service.nix`: the checking host has no KVM.
  requiredFeatures.kvm = false;
  # The image's modules set its `nixpkgs.pkgs`.
  node.pkgsReadOnly = false;

  nodes.host =
    { nodes, ... }:
    let
      router = nodes.outside.networking;
    in
    {
      imports = hostModules;
      systemd.services.lexe-cloud-hostd.serviceConfig.ExecStart = lib.mkForce (socat "0.0.0.0" 7443);
      systemd.services.lexe-bot-provider-proxy.serviceConfig.ExecStart = lib.mkForce (
        socat "127.0.0.1" 7445
      );
      systemd.services.lexe-bot-search-proxy.serviceConfig.ExecStart = lib.mkForce (
        socat "127.0.0.1" 7446
      );
      # The test's network, in place of Azure's eth0 and what its DHCP
      # gives: the outside machine is the router and resolver.
      lexe-cloud.externalInterface = "eth1";
      networking.defaultGateway = {
        address = router.primaryIPAddress;
        interface = "eth1";
      };
      networking.defaultGateway6 = {
        address = router.primaryIPv6Address;
        interface = "eth1";
      };
      networking.nameservers = [ router.primaryIPAddress ];
      # Containers bind in the host's Nix database, which nothing here makes:
      # registering the store image's paths fails, as the image is read-only.
      # The Nix daemon makes its socket's directory itself.
      systemd.tmpfiles.rules = [ "d /nix/var/nix/db 0755 root root -" ];
      virtualisation = {
        cores = 4;
        memorySize = 3072;
        # As `tenant-boot.nix`: nspawn binds the store into containers
        # idmapped, which a store shared from the host over 9p can't be.
        useNixStoreImage = true;
        writableStore = false;
      };
    };

  nodes.outside =
    { config, nodes, ... }:
    {
      # For a slot's burst of new connections.
      virtualisation.cores = 2;
      networking.firewall.enable = false;
      networking.interfaces.eth1.ipv6.routes = [
        {
          address = tenant6;
          prefixLength = 64;
          via = nodes.host.networking.primaryIPv6Address;
        }
      ];
      # The host's resolver, and the public and cloud resolvers containers may
      # not reach.
      services.dnsmasq = {
        enable = true;
        resolveLocalQueries = false;
        settings = {
          listen-address = [
            config.networking.primaryIPAddress
            outside.google
            outside.wireServer
          ];
          bind-dynamic = true;
          no-resolv = true;
          # Answers as a resolver does for a name it has no record of, or
          # none of the type asked (NXDOMAIN, or no data), rather than
          # refusing: the host's resolver turns a refusal into SERVFAIL,
          # which a container's retries until a probe's lookup times out.
          local = "/#/";
          host-record = [
            "lexe.app,${outside.web}"
            "smtp.gmail.com,${outside.mail}"
            "ipv6.google.com,${outside.web6}"
          ];
        };
      };
      # The probes' addresses, on its loopback.
      systemd.services.lexe-cloud-stand-in-addresses = {
        wantedBy = [ "multi-user.target" ];
        before = [
          "dnsmasq.service"
          "lexe-cloud-stand-ins.service"
        ];
        serviceConfig = {
          Type = "oneshot";
          RemainAfterExit = true;
          ExecStart = map (address: "${lib.getExe' pkgs.iproute2 "ip"} addr add ${address} dev lo") (
            lib.attrValues outside
          );
        };
      };
      systemd.services.lexe-cloud-stand-ins = {
        wantedBy = [ "multi-user.target" ];
        requires = [ "lexe-cloud-stand-in-addresses.service" ];
        serviceConfig = {
          ExecStart = lib.concatStringsSep " " [
            "${listen}"
            "${outside.cloudflare}:443"
            "${outside.cloudflare}:853"
            "${outside.web}:443"
            "${outside.mail}:25"
            "${outside.mail}:465"
            "${outside.mail}:587"
            "[${outside.web6}]:443"
            "${outside.imds}:80"
            "${outside.wireServer}:80"
            "${outside.wireServer}:32526"
            "${outside.neighbour}:22022"
          ];
        };
      };
    };

  testScript = ''
    tenants = {"slot1": "10.231.2.2", "slot2": "10.231.3.2"}


    def reaches(address, port):
        return f"timeout 5 bash -c '</dev/tcp/{address}/{port}'"


    # The outside's listeners, through the host's routes, and hostd's and the
    # provider proxy's.
    start_all()
    host.wait_for_unit("multi-user.target")
    for address, port in [
        ("${outside.cloudflare}", 443),
        ("${outside.web6}", 443),
        ("127.0.0.1", 7443),
        ("127.0.0.1", 7445),
    ]:
        host.wait_until_succeeds(reaches(address, port))

    # Each slot's container, as hostd starts it, but on a tmpfs and without its
    # home; its root opens its firewall and serves the desktop's and the
    # tool server's ports.
    for slot in tenants:
        root = f"/var/lib/nixos-containers/{slot}"
        host.succeed(
            f"mkdir {root}",
            f"mount -t tmpfs -o mode=755 {slot} {root}",
            f"systemctl start container@{slot}",
            f"lexe-cloud-tenant run {slot} -- iptables -I nixos-fw -j nixos-fw-accept",
            f"systemd-run -M {slot} --unit=lexe-cloud-stand-ins ${listen}"
            " [::]:5901 [::]:5902 [::]:5903 [::]:3300",
        )
    for address in tenants.values():
        for port in [5901, 5902, 5903, 3300]:
            host.wait_until_succeeds(reaches(address, port))

    # The host forwards IPv6, and slot1's container has an address and a
    # route through it, which the host reaches. Each side knows the other's
    # MAC, as the host's input chain drops a container's neighbour discovery.
    tenant1 = "lexe-cloud-tenant run slot1 --"
    gateway6 = host.succeed(
        "ip -6 -o addr show scope link dev ve-slot1 | awk '{ sub(\"/.*\", \"\", $4); print $4 }'"
    ).strip()
    gateway_mac = host.succeed("cat /sys/class/net/ve-slot1/address").strip()
    tenant_mac = host.succeed(f"{tenant1} cat /sys/class/net/eth0/address").strip()
    host.succeed(
        "sysctl -w net.ipv6.conf.all.forwarding=1",
        "ip -6 route add ${tenant6}/64 dev ve-slot1",
        f"ip -6 neigh add ${tenant6}2 lladdr {tenant_mac} dev ve-slot1 nud permanent",
        f"{tenant1} ip -6 addr add ${tenant6}2/64 dev eth0 nodad",
        f"{tenant1} ip -6 neigh add {gateway6} lladdr {gateway_mac} dev eth0 nud permanent",
        f"{tenant1} ip -6 route add default via {gateway6} dev eth0",
        "ping -6 -c 1 -W 5 ${tenant6}2",
    )

    host.copy_from_host("${./egress-probes.sh}", "/tmp/egress-probes.sh")
    status, output = host.execute("NEIGHBOUR=${outside.neighbour} bash /tmp/egress-probes.sh 2>&1")
    print(output)
    skipped = [line for line in output.splitlines() if line.startswith("skip ")]
    skipped.append("skip slot1: its ceiling's throughput: no stand-in (`egress-probes.sh ceiling`)")
    print("Skipped, not passed:", *skipped, sep="\n")
    assert status == 0, "a probe failed"
  '';
}
