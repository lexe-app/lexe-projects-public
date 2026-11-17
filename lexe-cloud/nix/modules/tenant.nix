# The NixOS system inside each tenant container, replacing proto's
# debootstrapped Ubuntu base: the `agent` user (uid 1000, password-less
# sudo, home on the tenant's LUKS volume), an Xfce desktop on TigerVNC's
# Xvnc on port 5901 with Brave as its browser, and a basic toolbox. Only
# the host reaches the VNC port: hostd serves it to the tenant's owner,
# end to end encrypted (hostd/src/desktop.rs).
# The agent installs its own toolchains (rustup, nvm, ...): nix-ld runs
# their generic Linux binaries, and only a host switched in place has a
# nix-daemon, for `nix shell` / `nix profile`.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  uid = 1000;

  # Chromium's own sandbox works in a tenant: renderers get nested user
  # and pid namespaces with seccomp. /dev/shm in a container is small.
  # `--no-first-run` skips Brave's welcome, whose last step turns on crash
  # reports. The flags are the package's, so they apply however Brave opens.
  brave = pkgs.brave.override {
    commandLineArgs = "--disable-dev-shm-usage --no-first-run";
  };
  # The desktop's launcher runs `brave` from PATH rather than a store path,
  # so that it outlives the release that put it in the home. Xfce shows a
  # busy pointer from its double-click until a Brave window appears.
  braveLauncher = pkgs.makeDesktopItem {
    name = "brave";
    desktopName = "Brave";
    exec = "brave %U";
    icon = "brave-browser";
    startupNotify = true;
    startupWMClass = "brave-browser";
    categories = [
      "Network"
      "WebBrowser"
    ];
  };

  # Stops the session's programs while their display and session bus are
  # up. systemd alone would signal every process at once, and again when
  # the main script exits: Brave aborts as its bus goes away, or dies at the
  # second SIGTERM before it has saved, and starts next time as after a
  # crash. Each program gets one SIGTERM, and a SIGCONT in case it is
  # stopped, then 5 s to exit before SIGKILL; systemd stops Xvnc and the
  # bus after.
  stopSession = pkgs.writeShellScript "lexe-cloud-desktop-stop" ''
    read -r cgroup < /proc/self/cgroup
    procs=/sys/fs/cgroup''${cgroup#0::}/cgroup.procs

    # The unit's processes but Xvnc, the bus, the main script and this one.
    programs() {
      local pid pids comm
      mapfile -t pids < "$procs"
      for pid in "''${pids[@]}"; do
        case $pid in "$$" | "$BASHPID" | "$MAINPID") continue ;; esac
        read -r comm < "/proc/$pid/comm" || continue
        case $comm in Xvnc | dbus-daemon) ;; *) echo "$pid" ;; esac
      done 2>/dev/null
    }

    # Each is asked once, as are those that start meanwhile: the bus starts
    # services on demand.
    declare -A asked
    for _ in {1..50}; do
      pids=$(programs)
      [[ -n $pids ]] || exit 0
      for pid in $pids; do
        [[ -v asked[$pid] ]] && continue
        asked[$pid]=1
        kill -TERM "$pid" && kill -CONT "$pid"
      done 2>/dev/null
      sleep 0.1
    done
    echo "Killing the session's programs still running after 5 s"
    kill -KILL $(programs) 2>/dev/null
    exit 0
  '';

  # The firewall opens the VNC port once the session is up. hostd serves
  # the desktop as soon as the port accepts, and a viewer resizes the
  # screen as it connects: xfdesktop, starting meanwhile, would miss the
  # resize and draw the desktop at Xvnc's first size.
  iptables = lib.getExe' config.networking.firewall.package "iptables";
  vncRule = "nixos-fw -p tcp --dport 5901 -j nixos-fw-accept";
  openVnc = pkgs.writeShellScript "lexe-cloud-desktop-open" ''
    # Waits, for at most 5 s, until xfdesktop has drawn the desktop. Xfce
    # starts it after its window manager and panel.
    for _ in {1..50}; do
      DISPLAY=:1 ${lib.getExe pkgs.xprop} -root _XROOTPMAP_ID |
        grep -q 'pixmap id' && break
      sleep 0.1
    done
    ${iptables} -I ${vncRule}
  '';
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

  # eth0's static address comes from the host, and so does the nameserver
  # resolved uses: the host's resolver, at the gateway.
  networking.useHostResolvConf = false;
  services.resolved = {
    enable = true;
    settings.Resolve.LLMNR = false;
  };

  services.xserver.desktopManager.xfce = {
    enable = true;
    enableScreensaver = false;
  };
  fonts.enableDefaultPackages = true;

  # Brave is the default browser. Xfce's Web Browser launchers follow
  # helpers.rc, and `xdg-open` and other programs mimeapps.list. /etc/xdg
  # comes before the helpers.rc Xfce ships, which names Firefox.
  environment.etc."xdg/xfce4/helpers.rc".text = ''
    WebBrowser=brave
  '';
  xdg.mime.defaultApplications = lib.genAttrs [
    "text/html"
    "x-scheme-handler/http"
    "x-scheme-handler/https"
  ] (_: "brave-browser.desktop");

  # Xfce takes two clicks as a double-click only within 400 ms, where macOS
  # and Windows allow 500 ms: a double-click that opens an icon on the
  # user's own computer would only select it here. xfconf merges this over
  # the xsettings Xfce ships, and a value set in the home still wins.
  environment.etc."xdg/xfce4/xfconf/xfce-perchannel-xml/xsettings.xml".text = ''
    <?xml version="1.0" encoding="UTF-8"?>
    <channel name="xsettings" version="1.0">
      <property name="Net" type="empty">
        <property name="DoubleClickTime" type="int" value="500"/>
      </property>
    </channel>
  '';

  # Xvnc on :1 and port 5901, without authentication since only hostd
  # reaches it, and an Xfce session on it. Xvnc shares the clipboard with
  # the viewer, but not the primary selection: selecting text is not
  # copying it. A paste from the viewer still sets both, for programs that
  # paste the primary selection.
  systemd.services.lexe-cloud-desktop = {
    description = "lexe.cloud desktop (Xvnc on :5901 + Xfce)";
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
      # As root, to reach programs the agent started with sudo.
      ExecStop = "+${stopSession}";
      ExecStartPost = "+${openVnc}";
      ExecStopPost = "-+${iptables} -D ${vncRule}";
    };
    script = ''
      # The session needs a login shell's environment (PATH, XDG_*).
      . ${config.system.build.setEnvironment}
      export DISPLAY=:1 XDG_RUNTIME_DIR=/run/user/${toString uid}

      # A launcher on the desktop, put there once. Copies from before 0.0.12
      # get the keys for its busy pointer. Homes from 0.0.1 also have its
      # Chrome launcher, which no longer runs.
      rm -f ~/Desktop/chrome.desktop
      if [ ! -e ~/Desktop/brave.desktop ]; then
        install -D -m 755 ${braveLauncher}/share/applications/brave.desktop \
          ~/Desktop/brave.desktop
      elif ! grep -q '^StartupNotify=' ~/Desktop/brave.desktop; then
        sed -i 's/^\[Desktop Entry\]$/&\nStartupNotify=true\nStartupWMClass=brave-browser/' \
          ~/Desktop/brave.desktop
      fi

      # Xvnc sends a changing screen at most 20 times a second, not its
      # default 60: scrolling, video and a dragged window change much of the
      # screen every frame, so what they send grows with the frame rate.
      ${lib.getExe' pkgs.tigervnc "Xvnc"} :1 -geometry 1440x900 -depth 24 \
        -SecurityTypes None -rfbport 5901 -AlwaysShared -SendPrimary=0 \
        -FrameRate=20 &
      xvnc=$!
      for _ in $(seq 50); do
        ${lib.getExe pkgs.xdpyinfo} >/dev/null 2>&1 && break
        sleep 0.2
      done
      # No `--exit-with-session`: the unit ends the bus with the rest, and
      # the watcher it starts can hold a stop for 3 s.
      ${lib.getExe' pkgs.dbus "dbus-launch"} \
        ${lib.getExe' pkgs.xfce4-session "xfce4-session"} &
      wait "$xvnc"
    '';
  };

  environment.systemPackages = with pkgs; [
    brave
    curl
    file
    gcc
    git
    gnumake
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
    xdg-utils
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
