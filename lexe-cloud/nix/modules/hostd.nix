# lexe-cloud-hostd, the host's daemon. It serves the attestation document
# on its own TLS endpoint (port 7443, open to all) from the vTPM, through
# tpm2-tools, and Azure's IMDS; the AK certificate's intermediates are
# vendored, not fetched. On provision it opens a tenant's data disk (an
# attached Azure disk) and instance volume and starts the tenant in one of
# the host's slots (host.nix), with its tenant service if it asks for one.
# Also writes /etc/lexe-cloud/release.json, the release the document claims.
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
        The bearer token that listing and sleeping tenants take. Made
        from 32 random bytes at first start if missing, for an operator
        to read. Null reads it from the VM's user data, where the control
        plane puts it when it creates the VM.
      '';
    };
  };

  config = {
    environment.etc.${releaseFile}.text = builtins.toJSON { inherit (cfg.release) version debug; };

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
      # It reads the release file only at start.
      restartTriggers = [ config.environment.etc.${releaseFile}.source ];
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
          ++ lib.optional (tokenFile != null) "--control-token-file ${tokenFile}"
        );
        Restart = "always";
        RestartSec = "2s";

        # SIGINT starts a graceful shutdown, which sleeps every tenant.
        KillSignal = "SIGINT";
        TimeoutStopSec = "2min";

        # Disable coredumps, which would write the TLS key and tenants' keys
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
