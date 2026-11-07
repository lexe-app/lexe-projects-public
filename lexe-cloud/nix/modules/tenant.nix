# The NixOS system inside each tenant container, replacing proto's
# debootstrapped Ubuntu base: the `agent` user (uid 1000, password-less
# sudo, home on the tenant's LUKS volume), an Xfce desktop on TigerVNC's
# Xvnc served by noVNC on port 6080, Google Chrome, and a basic toolbox.
# The agent installs its own toolchains (rustup, nvm, ...): nix-ld runs
# their generic Linux binaries, and the host's nix-daemon serves
# `nix shell` / `nix profile`.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  uid = 1000;

  # Chrome's own sandbox works in a tenant: renderers get nested user and
  # pid namespaces with seccomp. /dev/shm in a container is small.
  chrome = pkgs.writeShellScriptBin "chrome" ''
    exec ${lib.getExe pkgs.google-chrome} --disable-dev-shm-usage --no-first-run "$@"
  '';
  chromeLauncher = pkgs.makeDesktopItem {
    name = "chrome";
    desktopName = "Google Chrome";
    exec = "chrome %U";
    icon = "google-chrome";
    categories = [
      "Network"
      "WebBrowser"
    ];
  };
in
{
  users.groups.agent.gid = uid;
  users.users.agent = {
    inherit uid;
    isNormalUser = true;
    group = "agent";
    extraGroups = [ "wheel" ];
    # Gives the agent /run/user/1000 and a user manager without a login.
    linger = true;
  };
  security.sudo.wheelNeedsPassword = false;

  # eth0's static address comes from the host, and so do the nameservers
  # resolved uses.
  networking.useHostResolvConf = false;
  services.resolved = {
    enable = true;
    settings.Resolve.LLMNR = false;
  };
  networking.firewall.allowedTCPPorts = [ 6080 ];

  services.xserver.desktopManager.xfce = {
    enable = true;
    enableScreensaver = false;
  };
  fonts.enableDefaultPackages = true;

  # Xvnc on :1 (localhost only), an Xfce session on it, and noVNC on 6080,
  # which only the host can reach.
  systemd.services.lexe-cloud-desktop = {
    description = "lexe.cloud desktop (Xvnc + Xfce + noVNC on :6080)";
    wantedBy = [ "multi-user.target" ];
    wants = [ "user@${toString uid}.service" ];
    after = [
      "network.target"
      "user@${toString uid}.service"
    ];
    serviceConfig = {
      User = "agent";
      Group = "agent";
      WorkingDirectory = "/home/agent";
      Restart = "on-failure";
      RestartSec = 2;
    };
    script = ''
      # The session needs a login shell's environment (PATH, XDG_*).
      . ${config.system.build.setEnvironment}
      export DISPLAY=:1 XDG_RUNTIME_DIR=/run/user/${toString uid}

      # A launcher on the desktop, put there once.
      if [ ! -e ~/Desktop/chrome.desktop ]; then
        install -D -m 755 ${chromeLauncher}/share/applications/chrome.desktop \
          ~/Desktop/chrome.desktop
      fi

      ${lib.getExe' pkgs.tigervnc "Xvnc"} :1 -geometry 1440x900 -depth 24 \
        -SecurityTypes None -localhost -rfbport 5901 -AlwaysShared &
      for _ in $(seq 50); do
        ${lib.getExe pkgs.xdpyinfo} >/dev/null 2>&1 && break
        sleep 0.2
      done
      ${lib.getExe' pkgs.dbus "dbus-launch"} --exit-with-session \
        ${lib.getExe' pkgs.xfce4-session "xfce4-session"} &
      exec ${lib.getExe pkgs.python3Packages.websockify} \
        --web=${pkgs.novnc}/share/webapps/novnc 0.0.0.0:6080 localhost:5901
    '';
  };

  environment.systemPackages = with pkgs; [
    chrome
    chromeLauncher
    curl
    file
    gcc
    git
    gnumake
    google-chrome
    htop
    jq
    openssl
    openssl.dev
    pkg-config
    python3
    ripgrep
    tmux
    unzip
    vim
    wget
    zip
  ];
  # Lets `pkg-config` find system libraries such as openssl for the
  # agent's builds; the linker wrapper adds their rpaths.
  environment.pathsToLink = [ "/lib/pkgconfig" ];
  environment.variables.PKG_CONFIG_PATH = "/run/current-system/sw/lib/pkgconfig";

  programs.nix-ld.enable = true;
  nix.settings.experimental-features = [
    "nix-command"
    "flakes"
  ];
}
