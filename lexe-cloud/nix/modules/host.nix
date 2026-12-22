# The shared confidential host: slots, each a NixOS container
# (systemd-nspawn) declared under `lexe-cloud.tenantSlots.<slot>`. Each slot
# gets its own user namespace (container root is an unprivileged 65536-wide
# host uid range), a private veth with NAT, an egress policy that lets it
# reach the internet and nothing else, ceilings on its bandwidth and on its
# new connections, and cgroup limits. hostd (hostd.nix) puts a provisioned
# container in a free slot: it opens the container's instance volume, LUKS2, as
# the container's root and starts the container, which boots as far as it
# does without its home while hostd waits for the data disk. It then opens
# that, LUKS2 too, at /run/lexe-cloud/homes/<slot>, and brings it into the
# container at /home/agent. Nothing starts a slot at boot. What runs inside
# comes from `lexe-cloud.tenantModule`.
#
# A container service, `lexe-cloud.tenantServices.<name>`, is a program that
# hostd runs for one container, on the host and outside it: the
# place for what the container's own root user must not reach. Each is a
# template unit whose instance is the slot, unprivileged and confined, and
# reaches only the internet and its own container.
#
# Containers see the host's /nix/store read-only. The image runs no Nix
# daemon (`image-based-appliance.nix`). Only a host switched in place has
# one, whose socket its containers reach: they can build and substitute
# into the shared store, but also fill the disk, load the daemon, and see
# which store paths other containers have added. Fine for the prototype.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  inherit (lib) mkOption types;
  cfg = config.lexe-cloud;
  lexePkgs = import ../pkgs { inherit pkgs; };

  # Where hostd mounts the instance volume: the container's root
  # directory. It must match hostd/src/storage.rs.
  containersDir = "/var/lib/nixos-containers";
  # Where hostd writes each container service's files, `<slot>/<name>/`. It must
  # match hostd/src/services.rs.
  servicesDir = "/run/lexe-cloud/services";

  # Containers never reach the host's network, each other, or link-local
  # services such as cloud metadata endpoints (IMDS, 169.254.169.254).
  deniedNetworks = [
    "10.0.0.0/8"
    "100.64.0.0/10"
    "127.0.0.0/8"
    "169.254.0.0/16"
    "172.16.0.0/12"
    "192.168.0.0/16"
  ]
  ++ cfg.tenantDeniedNetworks;

  # System calls a container is denied, on top of those nspawn denies it
  # already. Each reaches a part of the kernel with a long record of
  # privilege escalations that a desktop has no use for.
  deniedCalls = [
    # io_uring, a second way into most of the kernel's I/O. Programs that
    # try it, as libuv does, fall back to ordinary calls.
    "io_uring_setup"
    "io_uring_enter"
    "io_uring_register"
    # BPF programs and perf events, which nspawn denies already: no
    # bpftrace and no `perf` in a desktop.
    "bpf"
    "perf_event_open"
    # A userfaultfd stalls the kernel at a page fault of the caller's
    # choosing, which holds open the races exploits need. Only live
    # migration and a few debuggers use one.
    "userfaultfd"
    # The kernel's keyring. systemd in the container then gives its units
    # no session keyring, which nothing there reads; no Kerberos or NFS
    # credentials can be kept there either.
    "add_key"
    "keyctl"
    "request_key"
  ];

  # Each uid range also picks the slot's /24: uid base 131072 is
  # 10.231.2.0/24, with .1 on the host's side of the veth and .2 the
  # container's.
  subnet = slot: "10.231.${toString (slot.uidBase / 65536)}";
  gateway = slot: "${subnet slot}.1";
  tenantAddress = slot: "${subnet slot}.2";

  # Each slot's veth and the address the host serves it DNS on.
  dnsListeners = lib.concatStringsSep ", " (
    lib.mapAttrsToList (name: s: ''"ve-${name}" . ${gateway s}'') cfg.tenantSlots
  );

  # Each slot's ceiling on new connections, on its veth: each rule's `limit`
  # is a token bucket of its own.
  connectionLimits = lib.concatStringsSep "\n" (
    lib.mapAttrsToList (
      name: s:
      let
        rate = toString s.connectionRate;
        burst = toString (4 * s.connectionRate);
      in
      ''iifname "ve-${name}" ct state new limit rate over ${rate}/second burst ${burst} packets drop''
    ) cfg.tenantSlots
  );

  slotOptions = {
    options = {
      uidBase = mkOption {
        type = types.ints.positive;
        example = 131072;
        description = ''
          First host uid of the slot's 65536-wide uid range. Must be a
          multiple of 65536 between 131072 and 255 * 65536, and unique.
        '';
      };
      memory = mkOption {
        type = types.str;
        default = "5632M";
        description = ''
          MemoryMax of the slot's container. The default leaves a
          Standard_DC2es_v6 host, with 7.2 GiB and no swap, 1.7 GiB for
          itself, above its own peak of about 1.3.
        '';
      };
      cpu = mkOption {
        type = types.str;
        default = "200%";
        description = "CPUQuota of the slot's container.";
      };
      tasks = mkOption {
        type = types.ints.positive;
        default = 4096;
        description = "TasksMax of the slot's container.";
      };
      bandwidth = mkOption {
        type = types.ints.positive;
        default = 20;
        description = "Ceiling on the slot's traffic each way, in Mbit/s; its desktop's streams to hostd are exempt.";
      };
      connectionRate = mkOption {
        type = types.ints.positive;
        default = 50;
        description = "Ceiling on the new connections a second the slot opens to the internet, after a burst of 4 seconds' worth; those beyond it are dropped.";
      };
    };
  };

  serviceOptions = {
    options = {
      command = mkOption {
        type = types.str;
        example = "\${pkgs.lexebot}/bin/lexebot";
        description = "The service's command line, its unit's ExecStart.";
      };
      memory = mkOption {
        type = types.str;
        default = "512M";
        description = "MemoryMax of each of the service's units.";
      };
      cpu = mkOption {
        type = types.str;
        default = "50%";
        description = "CPUQuota of each of the service's units.";
      };
      tasks = mkOption {
        type = types.ints.positive;
        default = 256;
        description = "TasksMax of each of the service's units.";
      };
      serviceOnly = mkOption {
        type = types.bool;
        default = false;
        description = ''
          Whether a home awake without its desktop may run the service
          alone, in one of the host's service-only slots.
        '';
      };
    };
  };

  serviceUnit = name: "lexe-cloud-service-${name}";
  # The dynamic user, and group, of service `name`'s instance in `slot`.
  # Service names have no `_`, so no two instances share one.
  serviceUser = name: slot: "lexe-${name}_${slot}";
  # Every slot a service's instance runs in: the containers' and the
  # service-only ones.
  serviceSlots = lib.attrNames cfg.tenantSlots ++ cfg.serviceOnlySlotNames;
  # Runs a service's command in Landlock's scopes (hostd/src/bin).
  scope = lib.getExe' lexePkgs.lexe-cloud-hostd "lexe-cloud-scope";

in
{
  imports = [ ./warm-store.nix ];

  options.lexe-cloud = {
    tenantSlots = mkOption {
      type = types.attrsOf (types.submodule slotOptions);
      default = { };
      description = ''
        Slots, each a NixOS container of the same name that hostd
        starts for a provisioned container. A host with one slot is a dedicated
        host.
      '';
    };
    tenantServices = mkOption {
      type = types.attrsOf (types.submodule serviceOptions);
      default = { };
      description = ''
        Container services, by name: programs hostd runs for one container each,
        on the host and outside the container, when its client
        asks for one. A service reads its secret and its client's config
        from `$CREDENTIALS_DIRECTORY/secret` and `config`, and finds its
        container in `LEXE_CLOUD_SLOT`, `LEXE_CLOUD_TENANT_ID` and
        `LEXE_CLOUD_TENANT_ADDR`. A home awake without its desktop runs
        one alone, in a service-only slot, where it has no
        `LEXE_CLOUD_TENANT_ADDR`, and `LEXE_CLOUD_TENANT_ID` is the home's.
      '';
    };
    serviceOnlySlots = mkOption {
      type = types.ints.unsigned;
      default = 0;
      description = ''
        How many homes awake without their desktop the host runs at
        once: each its container service alone, with no container, in a
        slot of its own, `service1` to `serviceN`. A slot costs nothing
        until hostd starts a service in it.
      '';
    };
    serviceOnlySlotNames = mkOption {
      type = types.listOf types.str;
      internal = true;
      readOnly = true;
      default = map (n: "service${toString n}") (lib.range 1 cfg.serviceOnlySlots);
      description = "The service-only slots' names, `service1` to `serviceN`.";
    };
    tenantModule = mkOption {
      type = types.deferredModule;
      default = { };
      description = "NixOS configuration of every container.";
    };
    tenantDeniedNetworks = mkOption {
      type = types.listOf types.str;
      default = [ ];
      example = [ "168.63.129.16/32" ];
      description = ''
        IPv4 destinations containers may not reach besides private, loopback,
        CGNAT and link-local ranges, e.g. a cloud's platform endpoints.
      '';
    };
    externalInterface = mkOption {
      type = types.str;
      default = "eth0";
      description = "Interface container traffic is masqueraded out of.";
    };
  };

  config = {
    assertions =
      lib.mapAttrsToList (name: s: {
        assertion = lib.mod s.uidBase 65536 == 0 && s.uidBase >= 131072 && s.uidBase <= 255 * 65536;
        message = "lexe-cloud.tenantSlots.${name}.uidBase must be a multiple of 65536 in [131072, 255 * 65536]";
      }) cfg.tenantSlots
      ++ [
        {
          assertion = lib.allUnique (lib.mapAttrsToList (_: s: s.uidBase) cfg.tenantSlots);
          message = "lexe-cloud.tenantSlots.*.uidBase must be unique";
        }
      ]
      ++ lib.mapAttrsToList (name: _: {
        assertion = builtins.match "[a-z0-9-]{1,32}" name != null;
        message = "lexe-cloud.tenantServices.${name}: a name is 1 to 32 of a-z, 0-9 and -";
      }) cfg.tenantServices
      ++ lib.concatLists (
        lib.mapAttrsToList (
          name: _:
          map (
            slot:
            let
              user = serviceUser name slot;
            in
            {
              # systemd's portable user names.
              assertion = builtins.match "[a-zA-Z_][a-zA-Z0-9_-]{0,30}" user != null;
              message = "lexe-cloud.tenantServices.${name}: its user in slot ${slot}, ${user}, is not a user name of at most 31 of a-z, A-Z, 0-9, _ and -";
            }
          ) serviceSlots
        ) cfg.tenantServices
      )
      ++ [
        {
          assertion = cfg.tenantServices == { } || config.services.nscd.enable;
          message = "lexe-cloud.tenantServices resolve names through nscd, which must be enabled";
        }
        {
          assertion = lib.allUnique serviceSlots;
          message = "lexe-cloud.tenantSlots may not take a service-only slot's name, service1 to service${toString cfg.serviceOnlySlots}";
        }
        {
          # `lexe-cloud-scope` refuses to run a service unscoped.
          assertion =
            cfg.tenantServices == { } || lib.versionAtLeast config.boot.kernelPackages.kernel.version "6.12";
          message = "lexe-cloud.tenantServices run in Landlock's scopes, which need Linux 6.12 or later";
        }
      ];

    boot.enableContainers = true;
    environment.systemPackages = [ lexePkgs.lexe-cloud-tenant ];
    nix.settings.experimental-features = [
      "nix-command"
      "flakes"
    ];

    containers = lib.mapAttrs (name: s: {
      autoStart = false;
      privateNetwork = true;
      hostAddress = gateway s;
      localAddress = tenantAddress s;
      privateUsers = s.uidBase;
      extraFlags = [
        # Only `privateUsers = "pick"` makes nspawn idmap the root
        # directory; with a fixed base the default is `off`, and container
        # root could not write to its own /.
        "--private-users-ownership=map"
      ]
      # One flag a call: NixOS splits the flags at spaces. Denied calls fail
      # with EPERM.
      ++ map (call: "--system-call-filter=~${call}") deniedCalls;
      config = {
        imports = [ cfg.tenantModule ];
        # Reuse the host's package set, and with it its unfree allowlist.
        nixpkgs.pkgs = pkgs;
        # Its Nix talks to the host's daemon, which an image has none of.
        nix.daemon.enable = config.nix.daemon.enable;
        networking.nameservers = [ (gateway s) ];
        system.stateVersion = config.system.stateVersion;
      };
    }) cfg.tenantSlots;

    systemd.services =
      lib.mapAttrs' (
        name: s:
        let
          root = "${containersDir}/${name}";
        in
        lib.nameValuePair "container@${name}" {
          # Only on the container's instance volume, which hostd mounts:
          # anything written elsewhere would land on /var in the clear.
          unitConfig.AssertPathIsMountPoint = [ root ];
          # nspawn creates missing bind-mount parents owned by the container's
          # shifted root, which the mapped root shows as `nobody`; container
          # root could then not even `useradd -m`. Create them as root.
          # nspawn makes its mount tunnel, which hostd brings the home in
          # through, 0600 unless it is there already, and container root
          # could not reach the home in it. nspawn also refuses to start
          # while the mount it shares with the container is left over from
          # a stop that killed it.
          preStart = lib.mkAfter ''
            install -d -o 0 -g 0 -m 755 ${root}/home ${root}/nix ${root}/nix/var ${root}/nix/var/nix
            install -d -m 700 /run/systemd/nspawn/propagate
            install -d -m 755 /run/systemd/nspawn/propagate/${name}
            ${lib.getExe' pkgs.util-linux "umount"} -q /run/systemd/nspawn/unix-export/${name} || true
          '';
          # The bandwidth ceiling, on the host's end of the veth, which
          # container root can't reconfigure. Downloads leave the host through
          # it and are shaped, with cake's RTT for long paths so that single
          # flows fill it. Uploads arrive through it, where they can only be
          # policed, with 50 ms of burst; they arrive GSO-sized, so the
          # policer's MTU is the largest GSO packet. The desktop's streams to
          # hostd, its screen (5901), its sound (5902) and its browser service
          # (5903), are the user's own and exempt.
          postStart =
            let
              dev = "ve-${name}";
              rate = "${toString s.bandwidth}mbit";
            in
            lib.mkAfter ''
              tc qdisc replace dev ${dev} root cake bandwidth ${rate} rtt 300ms
              tc qdisc replace dev ${dev} clsact
              tc filter replace dev ${dev} ingress pref 1 protocol ip \
                flower dst_ip ${gateway s} ip_proto tcp src_port 5901-5903 action pass
              tc filter replace dev ${dev} ingress pref 2 matchall action police \
                rate ${rate} burst ${toString (s.bandwidth * 6250)} mtu 64kb conform-exceed drop/ok
            '';
          serviceConfig = {
            MemoryMax = s.memory;
            CPUQuota = s.cpu;
            TasksMax = s.tasks;
            # A sleep stops the container, whose own shutdown container root
            # could stretch: the host kills it after this. That is 5 s for
            # the desktop's programs and 2 s for its user manager's services
            # (tenant.nix), plus 10 s for the rest of the shutdown, which
            # takes 3 to 7.5 s on a test VM without KVM.
            TimeoutStopSec = "17s";
            # nspawn and every process of the container inherit these. A
            # container makes sockets of four families alone: any other
            # family is kernel code that only exploits reach for (SCTP,
            # AF_ALG, CAN and the like), and its first socket would load
            # its module. It costs packet capture (AF_PACKET, as tcpdump
            # uses).
            RestrictAddressFamilies = [
              "AF_UNIX"
              "AF_INET"
              "AF_INET6"
              "AF_NETLINK"
            ];
            # Native system calls alone, since a 32-bit program's
            # `socketcall` would pass the families' filter. 32-bit programs
            # can't run.
            SystemCallArchitectures = "native";
          };
        }
      ) cfg.tenantSlots
      # Each container service's template unit, whose instance is a slot. hostd
      # writes the service's files to `<slot>/<name>/` in `servicesDir`,
      # starts the unit for the slot's container, and stops it before the
      # container. A service-only slot's instance is a home awake without
      # its desktop, with no container.
      // lib.mapAttrs' (
        name: service:
        lib.nameValuePair "${serviceUnit name}@" {
          description = "lexe.cloud container service ${name} in %i";
          # Nothing of a container outlives hostd: the service stops with it,
          # even if it crashes, and before it when it stops.
          bindsTo = [ "lexe-cloud-hostd.service" ];
          after = [ "lexe-cloud-hostd.service" ];
          environment.LEXE_CLOUD_SLOT = "%i";
          serviceConfig = {
            Type = "exec";
            # The command execs in place of `scope`, as the main process.
            ExecStart = "${scope} ${service.command}";
            # LEXE_CLOUD_TENANT_ID
            EnvironmentFile = "${servicesDir}/%i/${name}/env";
            LoadCredential = [
              "secret:${servicesDir}/%i/${name}/secret"
              "config:${servicesDir}/%i/${name}/config"
            ];
            Restart = "on-failure";
            RestartSec = "2s";
            # SIGTERM, then SIGKILL after as long as hostd gives a service of
            # its own (hostd/src/services.rs).
            TimeoutStopSec = "5s";

            MemoryMax = service.memory;
            CPUQuota = service.cpu;
            TasksMax = service.tasks;

            # Hardening. Without `User=`, systemd would name the dynamic user
            # after the template, and every slot's instance would share one
            # uid, so each instance runs as a user of its own. In a PID
            # namespace of its own, it sees no process but its own. As their
            # PID 1, it gets only the signals it handles, and SIGKILL, so a
            # service that doesn't handle SIGTERM stops only at the SIGKILL
            # after `TimeoutStopSec`. Its System V IPC and POSIX message
            # queues are its own, and so is its cgroup tree, read-only,
            # which shows no other unit's counters.
            DynamicUser = true;
            User = serviceUser name "%i";
            Group = serviceUser name "%i";
            PrivatePIDs = true;
            PrivateIPC = true;
            CapabilityBoundingSet = "";
            LockPersonality = true;
            NoNewPrivileges = true;
            PrivateDevices = true;
            PrivateTmp = true;
            ProcSubset = "pid";
            ProtectClock = true;
            ProtectControlGroups = "strict";
            ProtectHome = true;
            ProtectHostname = true;
            ProtectKernelLogs = true;
            ProtectKernelModules = true;
            ProtectKernelTunables = true;
            ProtectProc = "invisible";
            ProtectSystem = "strict";
            RestrictAddressFamilies = [
              "AF_UNIX"
              "AF_INET"
              "AF_INET6"
            ];
            RestrictNamespaces = true;
            RestrictRealtime = true;
            RestrictSUIDSGID = true;
            SystemCallArchitectures = "native";
            SystemCallFilter = [ "@system-service" ];
            UMask = "0077";

            # Of the host's path sockets, it reaches only nscd's, for names,
            # and its credentials, which systemd mounts under the empty
            # `/run`: no daemon on the host acts for it, the Nix daemon's least
            # of all, whose builders would run outside its network policy. A
            # service's own module may bind another, as `lexebot.nix` does
            # systemd's notify socket.
            # Abstract sockets belong to the network namespace, which it
            # shares with the host to reach the internet: `scope` keeps it
            # from connecting to any other process's, and from signalling
            # any process but its own.
            TemporaryFileSystem = [
              "/run"
              "/nix/var"
            ];
            BindReadOnlyPaths = [ "/run/nscd/socket" ];

            # It binds no IP port, port 0 included, where the host's other
            # services and other slots' instances could reach it. A TCP socket
            # that listens unbound still gets a port of the kernel's choosing.
            SocketBindDeny = "any";

            # The internet, and none of what containers may not reach: not the
            # host, the VNet, link-local addresses or other containers. Its
            # slot's drop-in allows its own container, which wins over these.
            # Names resolve through the host's NSS (nscd's socket), so it needs
            # no DNS server on the host.
            IPAddressDeny = deniedNetworks ++ [
              "localhost"
              # 169.254.0.0/16, and of fe80::/10 only fe80::/64.
              "link-local"
              "fe80::/10"
              "multicast"
              "fc00::/7"
            ];
          };
        }
      ) cfg.tenantServices
      # Each service's instance in each slot reaches its own
      # container.
      // lib.listToAttrs (
        lib.concatLists (
          lib.mapAttrsToList (
            name: _:
            lib.mapAttrsToList (
              slot: s:
              lib.nameValuePair "${serviceUnit name}@${slot}" {
                overrideStrategy = "asDropin";
                environment.LEXE_CLOUD_TENANT_ADDR = tenantAddress s;
                serviceConfig.IPAddressAllow = "${tenantAddress s}/32";
              }
            ) cfg.tenantSlots
          ) cfg.tenantServices
        )
      )
      // {
        # Once boot has loaded its modules and `boot.kernelModules`, none
        # loads until the next boot: a container's root would otherwise
        # load one with a socket of its family, a link of its type or a
        # firewall rule of its match. The lock comes before hostd can wake a
        # container, and after the network hostd waits for, by which time
        # the host has loaded all it needs. What a desktop does that needs
        # another module fails instead.
        lexe-cloud-modules-lock = {
          description = "Lock kernel modules until reboot";
          wantedBy = [ "multi-user.target" ];
          requiredBy = [ "lexe-cloud-hostd.service" ];
          before = [ "lexe-cloud-hostd.service" ];
          wants = [ "network-online.target" ];
          after = [
            "network-online.target"
            "nftables.service"
            "systemd-modules-load.service"
            "systemd-udev-trigger.service"
          ];
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
          };
          # Lets the devices found at boot load their drivers first.
          script = ''
            udevadm settle
            echo 1 > /proc/sys/kernel/modules_disabled
          '';
        };
      };

    # The modules a wake loads beyond boot's, loaded at boot so that they
    # work under the lock: the container's veth, tc's for the slot's
    # ceilings (`postStart` above), and the matches of the container's own
    # firewall, which runs iptables through nft_compat, and of the rules
    # its desktop adds there.
    boot.kernelModules = [
      "veth"
      "act_gact"
      "act_police"
      "cls_flower"
      "cls_matchall"
      "sch_cake"
      "sch_ingress"
      "ip6t_rpfilter"
      "ipt_rpfilter"
      "nft_compat"
      "xt_conntrack"
      "xt_pkttype"
      "xt_tcpudp"
      # The host's DHCP client loads it before the network is up, which the
      # lock waits for; listed so that a lease late at boot still finds it.
      "af_packet"
      # hostd's volumes. The image's /var loads it at boot; a host whose
      # /var isn't dm-crypt, as the tests' are, would have none.
      "dm_crypt"
    ];

    # Containers reach the internet through the host. nftables matches
    # interface names with `*`, not iptables' `+`.
    networking.nat = {
      enable = true;
      internalInterfaces = [ "ve-*" ];
      inherit (cfg) externalInterface;
    };
    # Drops what a container sends from an address not routed to its
    # veth. Sent from another slot's address, it would be masqueraded
    # out, and the replies would reach that slot. NixOS's default from
    # 26.11 on, `loose`, takes an address routed anywhere.
    networking.firewall.checkReversePath = "strict";

    networking.nftables = {
      enable = true;
      tables.lexe-cloud = {
        family = "inet";
        content = ''
          # Containers reach the internet, except outbound mail and DNS
          # resolvers other than the host's, opening at most their slot's
          # `connectionRate` new connections a second. Nothing reaches a
          # container through the host but replies. No IPv6 is routed to them.
          chain forward {
            type filter hook forward priority filter - 10; policy accept;
            iifname "ve-*" oifname "ve-*" drop
            oifname "ve-*" ct state established,related accept
            oifname "ve-*" drop
            iifname "ve-*" ip daddr { ${lib.concatStringsSep ", " deniedNetworks} } drop
            iifname "ve-*" tcp dport { 25, 465, 587 } drop
            iifname "ve-*" meta l4proto { tcp, udp } th dport { 53, 853 } drop
            iifname "ve-*" meta nfproto ipv6 drop
            ${connectionLimits}
          }

          # The host serves containers DNS, each at its gateway address, and
          # nothing else; the host may still connect to them (e.g. hostd to
          # a desktop).
          chain input {
            type filter hook input priority filter - 10; policy accept;
            iifname "ve-*" ct state established,related accept
            iifname . ip daddr { ${dnsListeners} } meta l4proto { tcp, udp } th dport 53 accept
            iifname "ve-*" drop
          }

          # What a container sends another slot is dropped silently if the
          # slot runs (`forward`), but answered with an error by the slots'
          # unreachable route if it is empty. That error is dropped too, so
          # no container learns which slots are empty.
          chain output {
            type filter hook output priority filter - 10; policy accept;
            oifname "ve-*" icmp type destination-unreachable icmp code host-unreachable drop
          }
        '';
      };
    };

    # NixOS containers address their veths themselves. Keep networkd's
    # default for container veths (a DHCP server, link-local and pool
    # addresses, router advertisements) off them, so the host has one
    # address towards each container: its gateway.
    systemd.network.networks."10-lexe-cloud-tenants" = {
      matchConfig.Name = "ve-*";
      linkConfig.Unmanaged = true;
    };

    # An empty slot's container address has no route of its own, so the host
    # would send what connects to it out its default route. This route
    # refuses it at once instead (EHOSTUNREACH), and a running slot's own,
    # a /32 to its veth, outranks it. networkd sets it from the loopback's
    # `.network`, as the loopback is always there and has none of its own.
    systemd.network.networks."10-lexe-cloud-slots" = {
      matchConfig.Name = "lo";
      routes = [
        {
          Type = "unreachable";
          Destination = "10.231.0.0/16";
        }
      ];
    };

    # Containers resolve through the host's resolver at their gateway, which
    # resolved binds with IP_FREEBIND before the slot's veth exists. The NixOS
    # firewall lets DNS in on the veths; the `input` chain above narrows it to
    # each slot's own gateway. No LLMNR, which nothing here resolves by, and
    # which would listen on every address.
    services.resolved = {
      enable = true;
      settings.Resolve = {
        DNSStubListenerExtra = lib.mapAttrsToList (_: gateway) cfg.tenantSlots;
        LLMNR = false;
      };
    };
    networking.firewall.interfaces = lib.mapAttrs' (
      name: _:
      lib.nameValuePair "ve-${name}" {
        allowedTCPPorts = [ 53 ];
        allowedUDPPorts = [ 53 ];
      }
    ) cfg.tenantSlots;

    # The kernel log is host-wide; keep it from container root.
    boot.kernel.sysctl."kernel.dmesg_restrict" = 1;

    # Kernel hardening that costs a desktop nothing, mostly from nixpkgs'
    # former hardened profile.
    boot.kernel.sysctl = {
      # Nothing on the host uses io_uring, and only systemd, as root, uses
      # BPF. The second can't be undone until reboot.
      "kernel.io_uring_disabled" = 2;
      "kernel.unprivileged_bpf_disabled" = 1;
      # The kernel's default, kept: without CAP_SYS_PTRACE, a userfaultfd
      # catches faults in user space alone.
      "vm.unprivileged_userfaultfd" = 0;
      # Kernel addresses hidden even from CAP_SYSLOG, and constants blinded
      # in the BPF programs the JIT compiles, seccomp's filters among them,
      # against JIT spraying.
      "kernel.kptr_restrict" = 2;
      "net.core.bpf_jit_harden" = 2;
      # No magic SysRq, which Azure's serial console can send.
      "kernel.sysrq" = 0;
      # Setting a tty's line discipline loads no module for it.
      "dev.tty.ldisc_autoload" = 0;
      # ICMP redirects neither taken nor sent: nothing on a network changes
      # the host's routes, nor does the host suggest its containers'.
      "net.ipv4.conf.all.accept_redirects" = 0;
      "net.ipv4.conf.default.accept_redirects" = 0;
      "net.ipv4.conf.all.secure_redirects" = 0;
      "net.ipv4.conf.default.secure_redirects" = 0;
      "net.ipv6.conf.all.accept_redirects" = 0;
      "net.ipv6.conf.default.accept_redirects" = 0;
      "net.ipv4.conf.all.send_redirects" = 0;
      "net.ipv4.conf.default.send_redirects" = 0;
    };
    # No kexec (`kernel.kexec_load_disabled`) and no hibernation: the
    # running kernel can't be replaced but by a reboot.
    security.protectKernelImage = true;
    boot.kernelParams = [
      # Each slab cache apart, so that an overflow of one kind of object
      # can't reach objects of another.
      "slab_nomerge"
      # The kernel's defaults, kept: memory zeroed as it is allocated, and
      # the kernel stack at a random offset at each system call.
      "init_on_alloc=1"
      "randomize_kstack_offset=on"
      # Free pages handed out in a random order.
      "page_alloc.shuffle=1"
      # No vsyscall page, code at a fixed address that exploits jump to. It
      # costs 64-bit programs linked against glibc older than 2.14 (2011).
      "vsyscall=none"
      # No debugfs, the kernel's debugging internals.
      "debugfs=off"
    ];

    # Containers' and hostd's memory holds their secrets. systemd-coredump
    # would write a crashed process's core to /var in the clear, and even
    # when it keeps no core, log its environment, command line and open
    # files to the journal; NixOS without it writes cores to each
    # process's working directory. So the kernel pipes cores to `false`.
    # The pattern is host-wide, so containers' crashes go there too.
    systemd.coredump.enable = false;
    boot.kernel.sysctl."kernel.core_pattern" = "|${lib.getExe' pkgs.coreutils "false"}";

    # Container services' logs and containers' consoles go to the host's
    # journal, which would keep them on /var in the clear. So the journal
    # stays in /run, and no log survives a reboot; the machine ID, new at
    # each boot, already hid earlier boots' logs.
    services.journald.settings.Journal.Storage = "volatile";

    # With `map` ownership, files container root creates are owned by host
    # root on disk, setuid ones included; keep them from host users.
    systemd.tmpfiles.rules = [ "d ${containersDir} 0700 root root -" ];
  };
}
