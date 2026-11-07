# The lexe.bot profile of a tenant: confidential inference for its
# agent, ported from Max's
# home-manager modules (github.com/MaxFangX/.dotfiles
# home/mods/{confidential,tinfoil,maple}.nix): `tinfoil-proxy` on
# 127.0.0.1:3301 and `maple-proxy` on 127.0.0.1:3302 verify their enclaves
# and encrypt every request to them, `claude-code-router` on
# 127.0.0.1:3456 translates Claude Code's Anthropic Messages API to their
# OpenAI one, and `claude-confidential` runs Claude Code against the
# router with nonessential traffic off. All run as `agent`. Keys live in
# the tenant's home at ~/env/sensitive.sh (TINFOIL_API_KEY, optionally
# MAPLE_API_KEY), and the router idles until the Tinfoil key is there.
# Paseo and MCP wiring from the dotfiles are left out.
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

  # Without the Tinfoil key the router would serve unauthenticated, so
  # idle instead.
  routerStart = pkgs.writeShellApplication {
    name = "claude-code-router-start";
    runtimeInputs = [ pkgs.claude-code-router ];
    text = ''
      # shellcheck disable=SC1091
      [ -f "${envFile}" ] && . "${envFile}"
      if [ -z "''${TINFOIL_API_KEY:-}" ]; then
        echo "TINFOIL_API_KEY not set in ${envFile}; not starting" >&2
        exit 0
      fi
      export MAPLE_API_KEY="''${MAPLE_API_KEY:-}"
      # Nix-owned, so `ccr model` / `ccr ui` edits won't stick.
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
    pkgs.claude-code-router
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

  # The router idles without a key, so start it once one is dropped in.
  systemd.paths.claude-code-router = {
    wantedBy = [ "multi-user.target" ];
    pathConfig.PathModified = envFile;
  };
}
