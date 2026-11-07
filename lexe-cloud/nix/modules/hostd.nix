# lexe-cloud-hostd, the host's daemon. It serves the attestation document
# on its own TLS endpoint (port 7443, open to all) from the vTPM, through
# tpm2-tools, and Azure's IMDS. The AK certificate's intermediates are
# vendored, not fetched. Also writes /etc/lexe-cloud/release.json, the
# release the document claims.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  inherit (lib) mkOption types;
  cfg = config.lexe-cloud.release;
  lexePkgs = import ../pkgs { inherit pkgs; };
  port = 7443;
  releaseFile = "lexe-cloud/release.json";
in
{
  options.lexe-cloud.release = {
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

  config = {
    environment.etc.${releaseFile}.text = builtins.toJSON { inherit (cfg) version debug; };

    # Gives the `tss` group the kernel's TPM resource manager, /dev/tpmrm0.
    security.tpm2.enable = true;

    systemd.services.lexe-cloud-hostd = {
      description = "lexe.cloud host daemon";
      wantedBy = [ "multi-user.target" ];
      wants = [ "network-online.target" ];
      after = [ "network-online.target" ];
      path = [ pkgs.tpm2-tools ];
      # It reads the release file only at start.
      restartTriggers = [ config.environment.etc.${releaseFile}.source ];
      serviceConfig = {
        ExecStart = lib.concatStringsSep " " [
          (lib.getExe lexePkgs.lexe-cloud-hostd)
          "--platform azure-cvm"
          "--azure-vtpm-ca ${../../hostd/azure-vtpm-ca.pem}"
          "--listen 0.0.0.0:${toString port}"
        ];
        Restart = "always";
        RestartSec = 2;

        # SIGINT starts a graceful shutdown.
        KillSignal = "SIGINT";
        TimeoutStopSec = "30s";

        # Disable coredumps, which would write the TLS key to disk. Setting
        # this to "1" (i.e., 1 byte) also prevents the `coredump_pipe` handler
        # from running at all.
        # https://github.com/torvalds/linux/blob/v7.2/fs/coredump.c#L981-L999
        LimitCORE = "1";

        DynamicUser = true;
        SupplementaryGroups = [ "tss" ];
        DevicePolicy = "closed";
        DeviceAllow = [ "/dev/tpmrm0 rw" ];

        # Hardening
        CapabilityBoundingSet = "";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        NoNewPrivileges = true;
        ProcSubset = "pid";
        ProtectClock = true;
        ProtectControlGroups = true;
        ProtectHome = true;
        ProtectHostname = true;
        ProtectKernelLogs = true;
        ProtectKernelModules = true;
        ProtectKernelTunables = true;
        ProtectProc = "invisible";
        ProtectSystem = "strict";
        RestrictAddressFamilies = [
          "AF_INET"
          "AF_INET6"
        ];
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        SystemCallFilter = [
          "@system-service"
          "~@privileged"
        ];
        UMask = "0077";
      };
    };

    networking.firewall.allowedTCPPorts = [ port ];
  };
}
