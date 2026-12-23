# The host daemon serves its attestation document over TLS on port 7443,
# which is open to all. It reads the vTPM through tpm2-tools, queries Azure
# IMDS and uses the AK intermediate certificates bundled in the image.
# To provision a container, hostd claims a slot and starts the requested
# service, if any. It boots the container from its instance volume while
# waiting for the Azure data disk, then mounts it as the home directory.
#
# /etc/lexe-cloud/release.json names the release in the attestation
# document. With a KMS, /etc/lexe-cloud/key-service.json holds the policy
# hostd applies when releasing cached keys to other hosts.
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
  port = 7443;
  releaseFile = "lexe-cloud/release.json";
  keyServiceFile = "lexe-cloud/key-service.json";
  keyService = cfg.keyService.logPolicy != null;
  tokenFile = cfg.hostd.controlTokenFile;
in
{
  options.lexe-cloud = {
    release = {
      version = mkOption {
        type = types.str;
        default = "0.0.0";
        description = "Semver of the image release, which the attestation document claims.";
      };
      debug = mkOption {
        type = types.bool;
        default = false;
        description = "Whether the image has operator access; `debug-access.nix` sets it.";
      };
    };
    hostd.controlTokenFile = mkOption {
      type = types.nullOr types.str;
      default = null;
      example = "/var/lib/lexe-cloud/control-token";
      description = ''
        The bearer token that listing and sleeping containers take. Made
        from 32 random bytes at first start if missing, for an operator
        to read. Null reads it from the VM's user data, where the control
        plane puts it when it creates the VM.
      '';
    };
    keyService = {
      logPolicy = mkOption {
        type = types.nullOr (types.attrsOf types.anything);
        default = null;
        description = ''
          The release log's policy, as a client's `policy.json`: with it,
          hostd runs the KMS, which releases a cached key only to a
          host whose release this log proves. Its floor is ignored. In the
          image, so that the control plane can't change it.
        '';
      };
      maxDeposits = mkOption {
        type = types.ints.positive;
        default = 4096;
        description = ''
          The most owners the KMS holds at once, with a cached key or
          only records of one. At the cap, a new owner's cached key takes the
          place of the owner with only records whose latest is oldest, and
          is refused if every owner holds a cached key.
        '';
      };
      depositDays = mkOption {
        type = types.ints.positive;
        default = 30;
        description = ''
          How many days the KMS holds a cached key before it drops it.
          A client leaves it again before then.
        '';
      };
    };
  };

  config = {
    environment.etc.${releaseFile}.text = builtins.toJSON { inherit (cfg.release) version debug; };
    environment.etc.${keyServiceFile} = lib.mkIf keyService {
      text = builtins.toJSON ({ kind = "log"; } // cfg.keyService.logPolicy);
    };

    systemd.services.lexe-cloud-hostd = {
      description = "lexe.cloud host daemon";
      wantedBy = [ "multi-user.target" ];
      wants = [ "network-online.target" ];
      after = [ "network-online.target" ];
      path = with pkgs; [
        cryptsetup
        e2fsprogs
        tpm2-tools
        util-linux
      ];
      # hostd reads the release and KMS files only at startup.
      restartTriggers = [
        config.environment.etc.${releaseFile}.source
      ]
      ++ lib.optional keyService config.environment.etc.${keyServiceFile}.source;
      serviceConfig = {
        ExecStartPre = lib.optional (tokenFile != null) (
          pkgs.writeShellScript "lexe-cloud-control-token" ''
            [ -s ${tokenFile} ] && exit 0
            mkdir -p "$(dirname ${tokenFile})"
            ${lib.getExe pkgs.openssl} rand -hex 32 > ${tokenFile}
          ''
        );
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe lexePkgs.lexe-cloud-hostd)
            "--platform azure-cvm"
            "--azure-vtpm-ca ${../../hostd/azure-vtpm-ca.pem}"
            "--listen 0.0.0.0:${toString port}"
            "--data-disks /dev/disk/azure/scsi1"
          ]
          ++ map (slot: "--slot ${slot}") (lib.attrNames cfg.tenantSlots)
          ++ map (name: "--service ${name}") (lib.attrNames cfg.tenantServices)
          ++ map (slot: "--service-only-slot ${slot}") cfg.serviceOnlySlotNames
          ++ map (name: "--service-only-service ${name}") (
            lib.attrNames (lib.filterAttrs (_: service: service.serviceOnly) cfg.tenantServices)
          )
          ++ lib.optional (tokenFile != null) "--control-token-file ${tokenFile}"
          ++ lib.optionals keyService [
            "--key-service /etc/${keyServiceFile}"
            "--max-deposits ${toString cfg.keyService.maxDeposits}"
            "--deposit-days ${toString cfg.keyService.depositDays}"
          ]
        );
        Restart = "always";
        RestartSec = "2s";

        # SIGINT starts a graceful shutdown, which sleeps every container.
        KillSignal = "SIGINT";
        TimeoutStopSec = "2min";

        # Disable coredumps, which would write the TLS key and containers' keys
        # to disk. Setting this to "1" (i.e., 1 byte) also prevents the
        # `coredump_pipe` handler from running at all.
        # https://github.com/torvalds/linux/blob/v7.2/fs/coredump.c#L981-L999
        LimitCORE = "1";

        # Hardening
        #
        # hostd opens LUKS volumes, mounts them where the containers see them
        # and starts the containers, so it runs as root. Its mounts must land
        # in the host's mount namespace, so it sets no option that would give
        # it its own (ProtectSystem, ProtectHome, PrivateTmp, PrivateDevices,
        # ProtectKernel*, ProtectControlGroups, ProtectProc, ProtectHostname).
        # Running as root and mounting also rule out DynamicUser and
        # `~@privileged`.
        CapabilityBoundingSet = [
          "CAP_CHOWN"
          "CAP_DAC_OVERRIDE"
          "CAP_FOWNER"
          "CAP_IPC_LOCK"
          "CAP_MKNOD"
          "CAP_SYS_ADMIN"
          "CAP_SYS_RESOURCE"
        ];
        DeviceAllow = [
          "/dev/tpmrm0 rw"
          # Data disks, the loop devices behind instance volumes, and the
          # device-mapper devices opened on both.
          "block-sd rw"
          "block-loop rw"
          "/dev/loop-control rw"
          "block-device-mapper rw"
          "/dev/mapper/control rw"
        ];
        DevicePolicy = "closed";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        NoNewPrivileges = true;
        ProtectClock = true;
        RestrictAddressFamilies = [
          "AF_INET"
          "AF_INET6"
          # systemctl and udev
          "AF_UNIX"
          "AF_NETLINK"
        ];
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        SystemCallFilter = [
          "@system-service"
          "@mount"
        ];
        UMask = "0077";
      };
    };

    networking.firewall.allowedTCPPorts = [ port ];
  };
}
