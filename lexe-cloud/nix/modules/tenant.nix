# The NixOS system inside each container, replacing proto's
# debootstrapped Ubuntu base: the `agent` user (uid 1000, password-less
# sudo, home on the container's LUKS volume), an Xfce desktop on TigerVNC's
# Xvnc on port 5901 with Brave as its browser, its sound as Opus on port
# 5902, the browser service on port 5903, and a basic toolbox. From
# outside the container, only the host reaches the three ports: hostd serves
# them to the container's owner, end to end encrypted (hostd/src/desktop.rs,
# hostd/src/audio.rs, hostd/src/browser.rs).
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
  lexePkgs = import ../pkgs { inherit pkgs; };
  uid = 1000;
  # Where the desktop's sound is served. It must match hostd/src/audio.rs.
  audioPort = 5902;
  # Where the browser service listens. It must match hostd/src/browser.rs.
  browserPort = 5903;

  # Chromium's own sandbox works in a container: renderers get nested user
  # and pid namespaces with seccomp. /dev/shm in a container is small.
  # `--no-first-run` skips Brave's welcome, whose last step turns on crash
  # reports. `--password-store=basic` keeps its cookies and passwords under
  # Chromium's own key, as before the desktop had a keyring: under a key in
  # the keyring, which has no password and so adds nothing to the disk's
  # encryption, they would be lost if the keyring ever failed to start.
  # The flags are the package's, so they apply however Brave opens.
  brave = pkgs.brave.override {
    commandLineArgs = lib.concatStringsSep " " [
      "--disable-dev-shm-usage"
      "--no-first-run"
      "--password-store=basic"
    ];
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

  # Stops the session's programs while their display is still up. systemd
  # alone would signal every process at once, and again when the main
  # script exits: Brave dies at the second SIGTERM before it has saved, and
  # starts next time as after a crash. On the agent's user bus, some of the
  # programs run in the user manager rather than the unit: Brave moves
  # itself into a scope there, and the bus starts services there, such as
  # xfce4-notifyd and xfconfd.
  #
  # It asks the session's programs first, the unit's and the scopes', and
  # the user manager's services once those are gone: a program may call a
  # service as it exits and wait for the answer, as xfce4-panel asks
  # xfconfd whether its settings are locked. So each service is there to
  # answer, or the bus starts it for the call, and xfconfd saves the
  # settings once its last client has gone. Each gets one SIGTERM, and a
  # SIGCONT in case it is stopped, then has until SIGKILL to exit: a
  # program 5 s from the script's start, a service 2 s from when the
  # session's programs are gone. systemd stops Xvnc after. The user
  # manager, its bus and the sound outlive the unit.
  stopSession = pkgs.writeShellScript "lexe-cloud-desktop-stop" ''
    shopt -s nullglob
    # Now, in µs, by bash's own clock, which takes no fork to read.
    began=''${EPOCHREALTIME//[!0-9]/}
    read -r cgroup < /proc/self/cgroup
    unit=/sys/fs/cgroup''${cgroup#0::}
    manager=/sys/fs/cgroup/user.slice/user-${toString uid}.slice/user@${toString uid}.service

    # The processes of set `$1`: `session`, the unit's but Xvnc's, the main
    # script's and this one's, and those of the user manager's scopes, in
    # its slices; `services`, those of its services there but the bus's
    # and the sound's.
    programs() {
      local dir pid pids comm
      case $1 in
        session) set -- "$unit" "$manager"/*.slice/{,*.slice/}*.scope ;;
        services) set -- "$manager"/*.slice/{,*.slice/}*.service ;;
      esac
      for dir; do
        case $dir in
          */dbus-broker.service | */pipewire.service | \
            */pipewire-pulse.service | */wireplumber.service) continue ;;
        esac
        mapfile -t pids < "$dir/cgroup.procs" || continue
        for pid in "''${pids[@]}"; do
          case $pid in "$$" | "$BASHPID" | "$MAINPID") continue ;; esac
          read -r comm < "/proc/$pid/comm" || continue
          [[ $comm == Xvnc ]] || echo "$pid"
        done
      done 2>/dev/null
    }

    # A pipe nothing writes to, for `read -t` to wait on between turns: a
    # forked `sleep` can take longer than its wait in a slow VM.
    exec {pause}<> <(:)

    # Asks each program of set `$1` to stop, once, as those that start
    # meanwhile, until none is left; at `$2`, in µs, says `$3` and kills
    # what is left.
    stop() {
      local -A asked
      local pids pid
      while pids=$(programs "$1"); [[ -n $pids ]]; do
        if ((''${EPOCHREALTIME//[!0-9]/} >= $2)); then
          echo "$3"
          # shellcheck disable=SC2086
          kill -KILL $pids 2>/dev/null
          return
        fi
        for pid in $pids; do
          [[ -v asked[$pid] ]] && continue
          asked[$pid]=1
          kill -TERM "$pid" && kill -CONT "$pid"
        done 2>/dev/null
        read -rt 0.1 -u "$pause"
      done
    }

    stop session $((began + 5000000)) \
      "Killing the session's programs still running after 5 s"
    stop services $((''${EPOCHREALTIME//[!0-9]/} + 2000000)) \
      "Killing the user manager's services still running 2 s after the session"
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

  # A login keyring as gnome-keyring writes one with no password:
  # unencrypted, and so unlocked from the daemon's start.
  loginKeyring = pkgs.writeText "login.keyring" ''
    [keyring]
    display-name=Login
    ctime=0
    mtime=0
    lock-on-idle=false
    lock-after=false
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

  # The container boots without its home, to this target, while hostd waits
  # for the data disk: the network, the system bus and name service, and
  # nothing that runs as the agent. The home's arrival starts the rest,
  # multi-user.target, which requires it.
  systemd.defaultUnit = "lexe-cloud-boot.target";
  systemd.targets.lexe-cloud-boot = {
    description = "lexe.cloud: the boot without the home";
    requires = [ "basic.target" ];
    after = [ "basic.target" ];
    wants = [
      "dbus.socket"
      "network-online.target"
      "network.target"
      "nscd.service"
      "systemd-oomd.service"
      "systemd-sysctl.service"
      "systemd-user-sessions.service"
    ];
  };
  # hostd mounts the home in nspawn's mount tunnel, where systemd sees no
  # mounts (it ignores /run/host), so it marks it with a file beside it.
  systemd.paths.lexe-cloud-home = {
    wantedBy = [ "lexe-cloud-boot.target" ];
    pathConfig.PathExists = "/run/host/incoming/home.ready";
  };
  systemd.services.lexe-cloud-home = {
    description = "lexe.cloud: the home, from the host";
    requiredBy = [ "multi-user.target" ];
    before = [ "multi-user.target" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
      ExecStartPost = "${lib.getExe' config.systemd.package "systemctl"} start --no-block multi-user.target";
    };
    # The home moves to where the root kept a mountpoint, hiding whatever
    # was written there before. The container's systemd made every mount
    # shared, and the kernel moves none from under a shared one.
    # Then Brave's profile lock goes: no program of the home runs anywhere
    # yet, so it is stale, but Brave refuses the profile while it names
    # another machine, as in a home from when each desktop was named after
    # its slot. Not at the desktop's start, which restarts while Brave may
    # run. As the agent, whose home it is; a failure holds up only Brave.
    script = ''
      mkdir -p /home/agent
      ${lib.getExe' pkgs.util-linux "mount"} --make-slave /run/host/incoming
      ${lib.getExe' pkgs.util-linux "mount"} --move /run/host/incoming/home /home/agent
      ${lib.getExe' pkgs.util-linux "setpriv"} --reuid=${toString uid} --regid=${toString uid} --clear-groups \
        rm -f /home/agent/.config/BraveSoftware/Brave-Browser/Singleton{Lock,Cookie,Socket} || true
    '';
  };
  # The users are made by userborn as the container boots, not by
  # activation's Perl, which spent 1.4 s of each start in the tenant-boot
  # check's VM, against userborn's 0.4 to 0.9 s. It makes no /etc/subuid,
  # whose ranges, from uid 100000, the container's 65536 uids can't map.
  services.userborn.enable = true;

  # Every desktop is the machine `desktop`, not named after its slot as
  # nspawn and NixOS's containers name it: a home wakes in whichever slot
  # is free, and programs that tie their state to the machine's name, as
  # Brave does its profile's lock, must find the same machine each time.
  networking.hostName = "desktop";

  # eth0's static address comes from the host, and so does the nameserver
  # resolved uses: the host's resolver, at the gateway.
  networking.useHostResolvConf = false;
  services.resolved = {
    enable = true;
    settings.Resolve.LLMNR = false;
  };
  # VNC's port opens once the session is up (`openVnc`). The encoder needs
  # no session: PipeWire runs in the agent's user manager, which lingers;
  # nor does the browser service.
  networking.firewall.allowedTCPPorts = [
    audioPort
    browserPort
  ];
  # The firewall's start, as at a restart of its unit, rebuilds its chain
  # without VNC's rule: it puts the rule back while the desktop runs.
  networking.firewall.extraCommands = ''
    if ${lib.getExe' config.systemd.package "systemctl"} is-active --quiet lexe-cloud-desktop.service; then
      ${iptables} -I ${vncRule}
    fi
  '';

  services.xserver.desktopManager.xfce = {
    enable = true;
    enableScreensaver = false;
  };
  # No polkit agent: it registers for its logind session, and the desktop,
  # a system service, has none. Nor has `agent` a password for it to ask;
  # sudo asks for none.
  environment.xfce.excludePackages = [ pkgs.polkit_gnome ];
  # Xfce's session starts gnome-keyring, the Secret Service, by its
  # wrapper. The wrapper's CAP_IPC_LOCK, which a container's bounding set
  # lacks, would fail its exec. Without it the daemon keeps its secrets in
  # memory it cannot lock, as nspawn's seccomp filter refuses mlock to a
  # container without that capability; the host has no swap to page them
  # to. The desktop makes its keyring.
  security.wrappers.gnome-keyring-daemon.capabilities = lib.mkForce "";
  # gvfs serves the file manager's trash and network places. A container
  # has no drives, phones or cameras for its volume monitors to watch, nor
  # FUSE to mount its places on.
  environment.sessionVariables = {
    GVFS_DISABLE_FUSE = "1";
    GVFS_REMOTE_VOLUME_MONITOR_IGNORE = "1";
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

  # Recommended policies, which the user can override in Brave's settings.
  # Brave continues where it left off at its next start: the desktop sleeps
  # when idle, and its tabs must be there when it wakes. That is Brave's own
  # default, though not Chromium's (the New Tab page); this keeps it should
  # Brave's default change. The address bar asks the search engine for no
  # suggestions: by default it sends the engine what is typed there, as it
  # is typed, and a desktop is private.
  environment.etc."brave/policies/recommended/lexe-cloud.json".text = builtins.toJSON {
    RestoreOnStartup = 1;
    SearchSuggestEnabled = false;
  };
  # Mandatory policies, which the user can't change.
  #
  # Brave sends no usage ping and no product analytics (P3A), both on by
  # default and both reports of how Brave is used. Brave takes these only
  # as mandatory policies. What it still sends by itself fetches its
  # updates, block lists, feature settings and spelling dictionary.
  #
  # Chromium otherwise sizes its caches by the disk's free space, so they
  # would take room in a home that its person may need. DiskCacheSize
  # holds the HTTP cache, and each code cache (JavaScript, WebAssembly),
  # to 128 MiB.
  environment.etc."brave/policies/managed/lexe-cloud.json".text = builtins.toJSON {
    BraveP3AEnabled = false;
    BraveStatsPingEnabled = false;
    DiskCacheSize = 128 * 1024 * 1024;
  };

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
  # reaches it, and an Xfce session on it. The session's bus is the agent's
  # user bus, PipeWire's too: each of its services runs once, with the
  # session's display, and the agent's programs outside the session reach
  # them. Xvnc shares the clipboard with the viewer, but not the primary
  # selection: selecting text is not copying it. A paste from the viewer
  # still sets both, for programs that paste the primary selection.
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
      export DBUS_SESSION_BUS_ADDRESS=unix:path=$XDG_RUNTIME_DIR/bus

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

      # The Secret Service's default keyring, the login keyring, made once:
      # gnome-keyring makes one only at a login, with its password, and a
      # desktop has none. Without it, no program could keep a secret there.
      # It has no password, so it asks for none; the home's volume is
      # encrypted.
      if [ ! -e ~/.local/share/keyrings/login.keyring ]; then
        mkdir -p -m 700 ~/.local/share/keyrings
        install -m 600 ${loginKeyring} ~/.local/share/keyrings/login.keyring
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
      # The services the bus starts, xfce4-notifyd among them, run in the
      # user manager, which has no display of its own.
      ${lib.getExe' pkgs.dbus "dbus-update-activation-environment"} --systemd DISPLAY
      ${lib.getExe' pkgs.xfce4-session "xfce4-session"} &
      wait "$xvnc"
    '';
  };

  # The desktop's sound: PipeWire, with its PulseAudio server, in the
  # agent's session, and a null sink, its only one and so its default, that
  # Brave and every other program plays into. No microphone: the desktop
  # has no source but the sink's monitor, and nothing reaches it from the
  # user's browser.
  services.pipewire = {
    enable = true;
    pulse.enable = true;
    extraConfig.pipewire."90-lexe-cloud-sink"."context.objects" = [
      {
        factory = "adapter";
        args = {
          "factory.name" = "support.null-audio-sink";
          "node.name" = "lexe-cloud";
          "node.description" = "Your browser";
          "media.class" = "Audio/Sink";
          "audio.position" = [
            "FL"
            "FR"
          ];
        };
      }
    ];
    # PipeWire outlives the desktop, so it must not hold the display it
    # finds in the user manager's environment: its module that plays X's
    # bell crashes it as Xvnc stops.
    extraConfig.pipewire."90-lexe-cloud-no-x11-bell"."context.properties"."module.x11.bell" = false;
  };

  # What plays into the default sink, to hostd, from the moment it
  # connects: one encoder for each connection, as Opus at 48 kHz, stereo,
  # in 20 ms frames, each packet in RTP behind its 16-bit length (RFC 4571).
  # 96 kb/s is the middle of the 64 to 128 kb/s Opus recommends for stereo
  # music. With DTX, which opusenc's default constrained VBR allows and CBR
  # would not, silence sends a 3-byte packet every 400 ms. GStreamer and its
  # plugins are in the desktop already, for Xfce's media player; the plugin
  # path names only those the pipeline needs, so that the first run's scan
  # is short.
  systemd.sockets.lexe-cloud-audio = {
    description = "lexe.cloud desktop sound (Opus on :${toString audioPort})";
    # Once the home is in, as all that runs as the agent.
    wantedBy = [ "multi-user.target" ];
    listenStreams = [ (toString audioPort) ];
    socketConfig = {
      Accept = true;
      NoDelay = true;
    };
  };
  systemd.services."lexe-cloud-audio@" = {
    description = "lexe.cloud desktop sound for one connection";
    environment = {
      PULSE_SERVER = "unix:/run/user/${toString uid}/pulse/native";
      GST_PLUGIN_SYSTEM_PATH_1_0 = lib.makeSearchPath "lib/gstreamer-1.0" (
        with pkgs.gst_all_1;
        [
          gstreamer.out
          gst-plugins-base
          gst-plugins-good
        ]
      );
      GST_REGISTRY_1_0 = "/var/cache/lexe-cloud-audio/registry.bin";
    };
    serviceConfig = {
      User = "agent";
      Group = "agent";
      StandardInput = "socket";
      StandardOutput = "socket";
      StandardError = "journal";
      CacheDirectory = "lexe-cloud-audio";
      # An encoder exits with an error once hostd hangs up; its instance
      # need not linger as failed.
      CollectMode = "inactive-or-failed";
      ExecStart = lib.concatStringsSep " " [
        (lib.getExe' pkgs.gst_all_1.gstreamer.bin "gst-launch-1.0")
        "-q pulsesrc device=@DEFAULT_MONITOR@"
        "! audio/x-raw,rate=48000,channels=2"
        "! opusenc bitrate=96000 frame-size=20 dtx=true"
        "! rtpopuspay dtx=true ! rtpstreampay"
        "! fdsink fd=1 sync=false"
      ];
    };
  };

  # The browser service, for the CLI's `lexe-cloud browser`: one request
  # per connection. Like lexe.bot's tool server, it takes no credentials:
  # hostd reaches it for the container's owner, and so does any program in
  # the container, as it can any browser it starts there.
  systemd.services.lexe-cloud-browser = {
    description = "lexe.cloud browser service (on :${toString browserPort})";
    # Once the home is in, as all that runs as the agent.
    wantedBy = [ "multi-user.target" ];
    # Its Brave, started at the first step, shows on the desktop's display.
    after = [
      "network.target"
      "lexe-cloud-desktop.service"
    ];
    serviceConfig = {
      User = "agent";
      Group = "agent";
      WorkingDirectory = "/home/agent";
      # When a page needs more memory than the desktop has, the kernel kills
      # its renderer: its tab shows Brave's crash page and the step fails.
      # By default systemd would then stop the whole unit, the service and
      # its Brave with it, and the next Brave would restore the page's tab
      # and load it again.
      OOMPolicy = "continue";
      Restart = "always";
      RestartSec = 2;
    };
    # A login shell's environment, as the desktop's commands have, puts
    # `brave` on its PATH.
    script = ''
      . ${config.system.build.setEnvironment}
      exec ${lib.getExe lexePkgs.lexe-cloud-client} browser serve --listen 0.0.0.0:${toString browserPort}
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
    # `notify-send`, for the agent's notifications on the desktop.
    libnotify
    openssl
    openssl.dev
    pkg-config
    # Readers for the documents the agent is given, such as attachments:
    # `pdftotext` and pypdf for PDFs, openpyxl for spreadsheets, python-docx
    # and python-pptx for Word and PowerPoint, `pandoc` for Word, OpenDocument,
    # EPUB, RTF and HTML, and `tesseract` for text in images and scans.
    pandoc
    poppler-utils
    (python3.withPackages (ps: [
      ps.openpyxl
      ps.pypdf
      ps.python-docx
      ps.python-pptx
    ]))
    # English and `osd` (page orientation) only: every language's data would
    # add a gigabyte.
    (tesseract.override {
      enableLanguages = [
        "eng"
        "osd"
      ];
    })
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
