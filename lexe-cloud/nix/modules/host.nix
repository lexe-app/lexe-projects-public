# The shared confidential host: one NixOS container (systemd-nspawn) per
# tenant, declared under `lexe-cloud.tenants.<name>`. Each tenant gets its own
# user namespace (container root is an unprivileged 65536-wide host uid
# range), a private veth with NAT and a firewall that only lets it reach
# the internet, cgroup limits, and a LUKS2 home volume that is created on
# first start, opened while the tenant runs and bound in at /home/agent.
# What runs inside comes from `lexe-cloud.tenantModule`. Replaces
# proto/host-setup.sh and proto/tenant.sh.
#
# Containers see the host's /nix/store and nix-daemon socket read-only.
# The socket still accepts connections, so a tenant can build and
# substitute into the shared store: that is how the agent installs tools,
# but it also lets a tenant fill the disk, load the daemon, and see which
# store paths other tenants have added. Fine for the prototype.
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

  tenantsDir = "/var/lib/lexe-cloud/tenants";
  # Where nixos-containers keeps each container's root directory.
  containersDir = "/var/lib/nixos-containers";

  # Tenants never reach the host's network, each other, or link-local
  # services such as cloud metadata endpoints.
  deniedNetworks = [
    "10.0.0.0/8"
    "100.64.0.0/10"
    "127.0.0.0/8"
    "169.254.0.0/16"
    "172.16.0.0/12"
    "192.168.0.0/16"
  ]
  ++ cfg.tenantDeniedNetworks;

  # Each uid range also picks the tenant's /24: uid base 131072 is
  # 10.231.2.0/24, with .1 on the host's side of the veth.
  subnet = tenant: "10.231.${toString (tenant.uidBase / 65536)}";

  tenantOptions = {
    options = {
      uidBase = mkOption {
        type = types.ints.positive;
        example = 131072;
        description = ''
          First host uid of the tenant's 65536-wide uid range. Must be a
          multiple of 65536 between 131072 and 255 * 65536, and unique.
        '';
      };
      memory = mkOption {
        type = types.str;
        default = "3G";
        description = "MemoryMax of the tenant's container.";
      };
      cpu = mkOption {
        type = types.str;
        default = "200%";
        description = "CPUQuota of the tenant's container.";
      };
      tasks = mkOption {
        type = types.ints.positive;
        default = 4096;
        description = "TasksMax of the tenant's container.";
      };
      homeSize = mkOption {
        type = types.str;
        default = "8G";
        description = "Size of the home volume when it is first created.";
      };
    };
  };

  # Creates (once), opens and mounts a tenant's home volume, or closes it.
  # The key sits next to the volume for the prototype; in the product it
  # is derived from the user's root seed and released to the attested host,
  # never stored at rest.
  homeVolume = pkgs.writeShellApplication {
    name = "lexe-cloud-home";
    runtimeInputs = with pkgs; [
      coreutils
      cryptsetup
      e2fsprogs
      util-linux
    ];
    text = ''
      action=$1 name=$2
      dir=${tenantsDir}/$name
      dm=lexe-cloud-$name-home

      case $action in
      open)
        size=$3
        umask 077
        install -d -m 700 ${tenantsDir} "$dir" "$dir/home"
        if [ ! -e "$dir/home.img" ]; then
          head -c 64 /dev/urandom > "$dir/home.key"
          # The key is 512 random bits, so skip the slow, memory-hungry
          # default KDF.
          truncate -s "$size" "$dir/home.img.new"
          cryptsetup luksFormat --type luks2 -q --pbkdf pbkdf2 \
            --pbkdf-force-iterations 1000 --key-file "$dir/home.key" \
            "$dir/home.img.new"
          cryptsetup open --key-file "$dir/home.key" "$dir/home.img.new" "$dm"
          mkfs.ext4 -q "/dev/mapper/$dm"
          cryptsetup close "$dm"
          mv "$dir/home.img.new" "$dir/home.img"
        fi
        [ -e "/dev/mapper/$dm" ] \
          || cryptsetup open --key-file "$dir/home.key" "$dir/home.img" "$dm"
        mountpoint -q "$dir/home" \
          || mount -o nosuid,nodev "/dev/mapper/$dm" "$dir/home"
        # The bind into the container is idmapped, so host uid 1000 is the
        # tenant's `agent` and the volume stays portable across uid ranges.
        chown 1000:1000 "$dir/home"
        chmod 700 "$dir/home"
        ;;
      close)
        if mountpoint -q "$dir/home"; then umount "$dir/home"; fi
        if [ -e "/dev/mapper/$dm" ]; then cryptsetup close "$dm"; fi
        ;;
      esac
    '';
  };
in
{
  options.lexe-cloud = {
    tenants = mkOption {
      type = types.attrsOf (types.submodule tenantOptions);
      default = { };
      description = "Tenants, each run as a NixOS container of the same name.";
    };
    tenantModule = mkOption {
      type = types.deferredModule;
      default = { };
      description = "NixOS configuration of every tenant container.";
    };
    tenantNameservers = mkOption {
      type = types.nonEmptyListOf types.str;
      description = "DNS servers tenants use; they may reach these on port 53 only.";
    };
    tenantDeniedNetworks = mkOption {
      type = types.listOf types.str;
      default = [ ];
      example = [ "168.63.129.16/32" ];
      description = ''
        IPv4 destinations tenants may not reach besides private, loopback,
        CGNAT and link-local ranges, e.g. a cloud's platform endpoints.
      '';
    };
    externalInterface = mkOption {
      type = types.str;
      default = "eth0";
      description = "Interface tenant traffic is masqueraded out of.";
    };
  };

  config = {
    assertions =
      lib.mapAttrsToList (name: t: {
        assertion = lib.mod t.uidBase 65536 == 0 && t.uidBase >= 131072 && t.uidBase <= 255 * 65536;
        message = "lexe-cloud.tenants.${name}.uidBase must be a multiple of 65536 in [131072, 255 * 65536]";
      }) cfg.tenants
      ++ [
        {
          assertion = lib.allUnique (lib.mapAttrsToList (_: t: t.uidBase) cfg.tenants);
          message = "lexe-cloud.tenants.*.uidBase must be unique";
        }
      ];

    boot.enableContainers = true;
    environment.systemPackages = [ lexePkgs.lexe-cloud-tenant ];
    nix.settings.experimental-features = [
      "nix-command"
      "flakes"
    ];

    containers = lib.mapAttrs (name: t: {
      autoStart = false;
      privateNetwork = true;
      hostAddress = "${subnet t}.1";
      localAddress = "${subnet t}.2";
      privateUsers = t.uidBase;
      extraFlags = [
        # Only `privateUsers = "pick"` makes nspawn idmap the root
        # directory; with a fixed base the default is `off`, and container
        # root could not write to its own /.
        "--private-users-ownership=map"
        "--bind=${tenantsDir}/${name}/home:/home/agent:idmap"
      ];
      config = {
        imports = [ cfg.tenantModule ];
        # Reuse the host's package set, and with it its unfree allowlist.
        nixpkgs.pkgs = pkgs;
        networking.nameservers = cfg.tenantNameservers;
        system.stateVersion = config.system.stateVersion;
      };
    }) cfg.tenants;

    systemd.services = lib.mkMerge (
      lib.mapAttrsToList (name: t: {
        "lexe-cloud-home@${name}" = {
          description = "lexe.cloud: ${name}'s home volume";
          unitConfig.StopWhenUnneeded = true;
          # Restarting it would stop the tenant, which requires it.
          restartIfChanged = false;
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
            ExecStart = "${lib.getExe homeVolume} open ${name} ${t.homeSize}";
            ExecStop = "${lib.getExe homeVolume} close ${name}";
          };
        };
        "container@${name}" = {
          requires = [ "lexe-cloud-home@${name}.service" ];
          after = [ "lexe-cloud-home@${name}.service" ];
          # nspawn creates missing bind-mount parents owned by the tenant's
          # shifted root, which the mapped root shows as `nobody`; tenant
          # root could then not even `useradd -m`. Create them as root.
          preStart =
            let
              root = "${containersDir}/${name}";
            in
            lib.mkAfter ''
              install -d -o 0 -g 0 -m 755 ${root}/home ${root}/nix ${root}/nix/var ${root}/nix/var/nix
            '';
          serviceConfig = {
            MemoryMax = t.memory;
            CPUQuota = t.cpu;
            TasksMax = t.tasks;
          };
        };
      }) cfg.tenants
    );

    # Tenants reach the internet through the host. nftables matches
    # interface names with `*`, not iptables' `+`.
    networking.nat = {
      enable = true;
      internalInterfaces = [ "ve-*" ];
      inherit (cfg) externalInterface;
    };

    networking.nftables = {
      enable = true;
      tables.lexe-cloud = {
        family = "inet";
        content = ''
          # Tenants may reach the internet and their nameservers, nothing
          # else. No IPv6 is routed to them.
          chain forward {
            type filter hook forward priority filter - 10; policy accept;
            iifname "ve-*" oifname "ve-*" drop
            iifname "ve-*" ip daddr { ${lib.concatStringsSep ", " cfg.tenantNameservers} } meta l4proto { tcp, udp } th dport 53 accept
            iifname "ve-*" ip daddr { ${lib.concatStringsSep ", " deniedNetworks} } drop
            iifname "ve-*" meta nfproto ipv6 drop
          }

          # Nothing on the host listens for tenants; the host may still
          # connect to them (e.g. to tunnel a desktop).
          chain input {
            type filter hook input priority filter - 10; policy accept;
            iifname "ve-*" ct state established,related accept
            iifname "ve-*" drop
          }
        '';
      };
    };

    # The kernel log is host-wide; keep it from tenant root.
    boot.kernel.sysctl."kernel.dmesg_restrict" = 1;

    # With `map` ownership, files tenant root creates are owned by host
    # root on disk, setuid ones included; keep them from host users.
    systemd.tmpfiles.rules = [ "d ${containersDir} 0700 root root -" ];
  };
}
