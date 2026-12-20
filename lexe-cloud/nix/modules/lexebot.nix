# lexe.bot's home: `lexebot`, built from `../lexe-bot`, as the container service
# `lexe-bot` on the host (`lexebot run`) and as each container's tool server
# (`lexebot computer`), and the proxies on the host that its model calls and
# web searches leave through.
{ lib, pkgs, ... }:
let
  lexePkgs = import ../pkgs { inherit pkgs; };
  lexebot = lib.getExe lexePkgs.lexebot;

  toolServerPort = 3300;
  proxyAddress = "127.0.0.1";
  proxyPort = 7445;
  # The search proxy's port, and its pin: Tinfoil's web search enclave, not
  # the model router the provider proxy picks.
  searchPort = 7446;
  searchPin = "--host websearch.tinfoil.sh --repo tinfoilsh/confidential-websearch";

  # `package`, a `tinfoil-proxy`, on the host's loopback, at `port`, which
  # verifies its enclave and seals each request to it. `args` pin the enclave.
  tinfoilProxy =
    {
      description,
      package,
      port,
      args ? [ ],
    }:
    {
      inherit description;
      wantedBy = [ "multi-user.target" ];
      wants = [ "network-online.target" ];
      after = [ "network-online.target" ];
      serviceConfig = {
        ExecStart = lib.concatStringsSep " " (
          [
            (lib.getExe package)
            "--bind ${proxyAddress}"
            "--port ${toString port}"
          ]
          ++ args
        );
        Restart = "always";
        RestartSec = 2;

        # Unprivileged and confined, as container services are (`host.nix`).
        # It keeps no key: `lexebot` sends the home's with each request.
        DynamicUser = true;
        CapabilityBoundingSet = "";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        NoNewPrivileges = true;
        PrivateDevices = true;
        PrivateTmp = true;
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
        # Tinfoil's enclaves, on the internet, and none of the host's
        # neighbours: no container, no VNet, no link-local service.
        IPAddressDeny = [
          "10.0.0.0/8"
          "100.64.0.0/10"
          "169.254.0.0/16"
          "172.16.0.0/12"
          "192.168.0.0/16"
          "link-local"
          "multicast"
          "fc00::/7"
        ];
      };
    };
in
{
  lexe-cloud.tenantServices.lexe-bot = {
    command = "${lexebot} run";
    # A home awake without its desktop runs it alone.
    serviceOnly = true;
  };

  # Its instances reach the proxies, on the host's loopback, besides what
  # every container service reaches. The address is all a cgroup's filter
  # names, so they connect to the loopback's other listeners too: hostd's
  # API, on every address, which drops every loopback peer unanswered.
  systemd.services."lexe-cloud-service-lexe-bot@".serviceConfig.IPAddressAllow = [
    "${proxyAddress}/32"
  ];
  # Each home calls its model provider through the provider proxy, at this
  # address.
  systemd.services."lexe-cloud-service-lexe-bot@".environment.LEXE_BOT_PROVIDER_URL =
    "http://${proxyAddress}:${toString proxyPort}/v1";
  # And starts once that proxy has, so its first turn after boot finds it.
  systemd.services."lexe-cloud-service-lexe-bot@".wants = [ "lexe-bot-provider-proxy.service" ];
  systemd.services."lexe-cloud-service-lexe-bot@".after = [ "lexe-bot-provider-proxy.service" ];
  # Its web searches go through the search proxy, which it doesn't wait for:
  # a slow search enclave must never hold up a home's start. A search made
  # before the proxy listens waits for it, up to the search's time limit,
  # and says search is down for now if it never does.
  systemd.services."lexe-cloud-service-lexe-bot@".environment.LEXE_BOT_SEARCH_URL =
    "http://${proxyAddress}:${toString searchPort}/mcp";

  # Every home on the host signs in from its address, which lexe.bot's
  # backend allows only so many sign-ins a minute, one per start. So a home
  # that keeps failing is restarted ever later: 2 s at first (host.nix), then
  # about twice as long each time, up to 5 minutes. It is never given up on,
  # as one that fails while lexe.bot is down must come back by itself, and
  # `lexebot run` resets the delay to 2 s once it has run for a while. It
  # says so on systemd's notify socket, which is bound in, as the service's
  # `/run` is empty (host.nix): systemd takes a message there only from the
  # unit's main process, and only about this unit.
  systemd.services."lexe-cloud-service-lexe-bot@" = {
    startLimitIntervalSec = 0;
    serviceConfig = {
      RestartSteps = 7;
      RestartMaxDelaySec = "5min";
      NotifyAccess = "main";
      BindReadOnlyPaths = [ "/run/systemd/notify" ];
    };
  };

  # A request's own `user_cache_secret`, which each of `lexebot`'s carries,
  # passes through; one without gets the proxy's, which it keeps in memory,
  # having no home to persist it in.
  systemd.services.lexe-bot-provider-proxy = lib.mkMerge [
    (tinfoilProxy {
      description = "lexe.bot's provider proxy (tinfoil-proxy)";
      package = lexePkgs.tinfoil-proxy;
      port = proxyPort;
    })
    {
      # It verifies the provider's enclave before it listens, seconds after
      # it starts. It counts as started once it listens, so the homes
      # ordered after it find it, or after 30 s, as a home does more than
      # call its model. The wait never fails, so a slow proxy is not
      # restarted for it.
      serviceConfig.ExecStartPost = pkgs.writeShellScript "lexe-bot-provider-proxy-listening" ''
        # `timeout` bounds even a connection attempt that hangs.
        listening='until (exec 3<>/dev/tcp/${proxyAddress}/${toString proxyPort}) 2>/dev/null; do
          ${pkgs.coreutils}/bin/sleep 0.1
        done'
        ${pkgs.coreutils}/bin/timeout 30 ${pkgs.bash}/bin/bash -c "$listening" ||
          echo "Not listening after 30 s; started anyway"
      '';
    }
  ];

  # With no wait for its port: nothing is ordered after it, so a wait would
  # only hold up the boot on a slow enclave.
  systemd.services.lexe-bot-search-proxy = tinfoilProxy {
    description = "lexe.bot's search proxy (tinfoil-proxy)";
    package = lexePkgs.tinfoil-proxy-search;
    port = searchPort;
    args = [ searchPin ];
  };

  lexe-cloud.tenantModule =
    { config, ... }:
    {
      networking.firewall.allowedTCPPorts = [ toolServerPort ];

      systemd.services.lexebot-computer = {
        description = "lexe.bot's tool server (lexebot computer)";
        wantedBy = [ "multi-user.target" ];
        after = [ "network.target" ];
        serviceConfig = {
          User = "agent";
          Group = "agent";
          WorkingDirectory = "/home/agent";
          Restart = "always";
          RestartSec = 2;
        };
        # Its commands run with a login shell's environment, as the desktop's
        # do. The container's only addresses are loopback and its own, which
        # the host gives it.
        script = ''
          . ${config.system.build.setEnvironment}
          exec ${lexebot} computer --listen 0.0.0.0:${toString toolServerPort}
        '';
      };
    };
}
