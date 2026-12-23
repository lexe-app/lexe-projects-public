# The lexe.bot profile of a container: confidential inference for its
# agent, ported from Max's
# home-manager modules (github.com/MaxFangX/.dotfiles
# home/mods/{confidential,tinfoil,maple}.nix): `tinfoil-proxy` on
# 127.0.0.1:3301 and `maple-proxy` on 127.0.0.1:3302 verify their enclaves
# and encrypt every request to them, `claude-code-router` on
# 127.0.0.1:3456 translates Claude Code's Anthropic Messages API to their
# OpenAI one, and `claude-confidential` runs Claude Code against the
# router with nonessential traffic off. All run as `agent`. Keys live in
# the container's home at ~/env/sensitive.sh (TINFOIL_API_KEY, optionally
# MAPLE_API_KEY), and the router idles until the Tinfoil key is there.
# Paseo and MCP wiring from the dotfiles are left out.
#
# A browser in the same desktop reaches these three ports, and a web page
# must get nothing done there. So each refuses, before anything else, a
# request with `Sec-Fetch-Site`, which a current browser adds to every
# request a page makes to a loopback address; with `Origin`, which a browser
# adds to a page's requests but its plain GETs and HEADs; or whose `Host` is
# not its own port on loopback, as when a page reaches it under a name of
# its own (DNS rebinding). It answers 403 with a fixed text, and logs
# nothing of the request. The proxies do so by a patch
# (`refuse-web-pages.patch` beside each package), the router by a preload
# (`claude-code-router-guard.js`). What runs as `agent` sends none of these
# and stays trusted: Claude Code through `claude-confidential`, and a `ccr`
# the person starts by hand, whose server is guarded all the same.
{ lib, pkgs, ... }:
let
  lexePkgs = import ../pkgs { inherit pkgs; };

  home = "/home/agent";
  envFile = "${home}/env/sensitive.sh";
  routerPort = 3456;

  routerConfig = pkgs.writeText "claude-code-router.json" (
    builtins.toJSON {
      LOG = false;
      HOST = "127.0.0.1";
      PORT = routerPort;
      APIKEY = "$TINFOIL_API_KEY";
      Providers = [
        {
          name = "tinfoil";
          api_base_url = "http://127.0.0.1:3301/v1/chat/completions";
          api_key = "$TINFOIL_API_KEY";
          models = [ "deepseek-v4-1-flash" ];
        }
        {
          name = "maple";
          api_base_url = "http://127.0.0.1:3302/v1/chat/completions";
          api_key = "$MAPLE_API_KEY";
          models = [
            "deepseek-v4-1-flash"
            "deepseek-v4-1-flash-1017-uncensored"
          ];
        }
      ];
      Router.default = "tinfoil,deepseek-v4-1-flash";
    }
  );

  # Wrap nixpkgs' `ccr` so it loads the guard through `NODE_OPTIONS`.
  # Child processes such as the server that `ccr code` starts also inherit
  # the preload. Keep the package name for `warm-store.nix`.
  router = pkgs.symlinkJoin {
    name = "claude-code-router-${pkgs.claude-code-router.version}";
    paths = [ pkgs.claude-code-router ];
    nativeBuildInputs = [ pkgs.makeBinaryWrapper ];
    postBuild = ''
      wrapProgram $out/bin/ccr \
        --set NODE_OPTIONS "--require=${./claude-code-router-guard.js}"
    '';
  };

  # Without a Tinfoil key the router would accept unauthenticated
  # requests, so exit before starting it.
  routerStart = pkgs.writeShellApplication {
    name = "claude-code-router-start";
    runtimeInputs = [ router ];
    text = ''
      # shellcheck disable=SC1091
      [ -f "${envFile}" ] && . "${envFile}"
      if [ -z "''${TINFOIL_API_KEY:-}" ]; then
        echo "TINFOIL_API_KEY not set in ${envFile}; not starting" >&2
        exit 0
      fi
      export MAPLE_API_KEY="''${MAPLE_API_KEY:-}"
      # Nix-owned, so `ccr model` / `ccr ui` edits won't stick, and under
      # the guard `ccr ui`'s page doesn't load in the desktop at all.
      mkdir -p ~/.claude-code-router
      ln -sfn ${routerConfig} ~/.claude-code-router/config.json
      # ccr idles if its pid file names a live process, even one from a
      # manual run, and the service is the only legitimate instance.
      rm -f ~/.claude-code-router/.claude-code-router.pid
      exec ccr start
    '';
  };

  mapleStart = pkgs.writeShellApplication {
    name = "maple-proxy-start";
    runtimeInputs = [
      pkgs.coreutils
      lexePkgs.maple-proxy
    ];
    text = ''
      state="''${XDG_STATE_HOME:-$HOME/.local/state}/maple-proxy"
      root="$state/cache-namespace-root"
      # Persisted so Maple's prompt cache survives proxy restarts.
      # Exactly 32 random bytes, padded base64.
      if [ ! -s "$root" ]; then
        mkdir -p "$state"
        (umask 077; head -c 32 /dev/urandom | base64 -w0 > "$root")
      fi
      MAPLE_CACHE_NAMESPACE_ROOT=$(cat "$root")
      export MAPLE_CACHE_NAMESPACE_ROOT
      exec maple-proxy --port 3302
    '';
  };

  wrapper = pkgs.writeShellApplication {
    name = "claude-confidential";
    runtimeInputs = [ lexePkgs.claude-code ];
    text = ''
      if [ -z "''${TINFOIL_API_KEY:-}" ]; then
        # shellcheck disable=SC1091
        [ -f "${envFile}" ] && . "${envFile}"
      fi
      : "''${TINFOIL_API_KEY:?not set in ${envFile}}"
      export ANTHROPIC_BASE_URL="http://127.0.0.1:${toString routerPort}"
      export ANTHROPIC_AUTH_TOKEN="$TINFOIL_API_KEY"
      export CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1
      export CLAUDE_CODE_MAX_CONTEXT_TOKENS=1048576
      # Transcripts hold full prompts and responses; keep them apart from
      # ~/.claude.
      export CLAUDE_CONFIG_DIR="$HOME/.local/state/claude-confidential"
      install -d -m 700 "$CLAUDE_CONFIG_DIR"
      # MCP servers only from `--mcp-config` (Paseo's), never from project
      # or user config: their tool schemas would ride along every turn.
      exec claude "$@" --strict-mcp-config
    '';
  };

  # One always-on service running as `agent`.
  agentService = description: exe: {
    inherit description;
    wantedBy = [ "multi-user.target" ];
    wants = [ "network-online.target" ];
    after = [ "network-online.target" ];
    serviceConfig = {
      User = "agent";
      Group = "agent";
      WorkingDirectory = home;
      ExecStart = exe;
      Restart = "on-failure";
      RestartSec = 5;
    };
  };
in
{
  environment.systemPackages = [
    lexePkgs.claude-code
    router
    wrapper
  ];

  systemd.services = {
    tinfoil-proxy = agentService "Tinfoil Proxy" (lib.getExe lexePkgs.tinfoil-proxy);
    maple-proxy = agentService "Maple Proxy" (lib.getExe mapleStart);
    claude-code-router = agentService "Claude Code Router" (lib.getExe routerStart) // {
      after = [
        "network-online.target"
        "tinfoil-proxy.service"
      ];
    };
  };

  # Retry startup when the environment file changes, for example when
  # the user adds the missing Tinfoil key.
  systemd.paths.claude-code-router = {
    wantedBy = [ "multi-user.target" ];
    pathConfig.PathModified = envFile;
  };
}
