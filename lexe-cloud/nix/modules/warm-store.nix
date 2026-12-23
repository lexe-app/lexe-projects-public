# Once hostd accepts connections, read the files a desktop needs at startup
# into the page cache. This speeds up the first desktop on a new host.
# The service reports what it read on the serial console. No other service
# waits for it to finish.
#
# A desktop may start during the warm-up. The OS disk's `none` scheduler
# ignores the unit's idle I/O class, so read in two passes. Read programs
# and libraries in parallel first. In tests, those reads had no noticeable
# effect on a desktop starting at the same time. Then use just two readers
# for the remaining files and directories to leave room for the desktop's
# small reads.
#
# A separate reader loads Brave's files during the first pass. Otherwise
# the browser can take half a minute to open at first launch. On a disk
# that delivered 45 MB/s, reading those files delayed a concurrent desktop
# start by about 10 seconds. Faster disks added at most a few seconds.
# Reading Brave's files before or after the first pass cost as much or more.
#
# We measured which files a desktop reads at startup. Look for those kinds
# of files in the closure of the container system, the host's container
# services and the tools hostd uses to start a container. Skip dependencies
# used only by applications that do not run at startup.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  # Every slot runs the same container system.
  tenants = lib.attrValues config.containers;
  tenant = (lib.head tenants).config;

  # The container's applications (`right`) and its other packages (`wrong`).
  packages = lib.partition (
    p:
    lib.elem (lib.getName p) [
      "brave"
      "claude-code"
      "claude-code-router"
      "claude-confidential"
      "gcc-wrapper"
      "git"
      "gnumake"
      "pandoc-cli"
      "poppler-utils"
      "python3"
      "tesseract"
      "vim"
    ]
  ) tenant.environment.systemPackages;
  browser = lib.findFirst (p: lib.getName p == "brave") null packages.right;

  # What a start runs. The services' commands are strings, so a file of
  # them carries their store paths into the closure.
  roots = [
    (pkgs.writeText "lexe-cloud-tenant-services" (
      lib.concatMapStrings (service: service.command + "\n") (
        lib.attrValues config.lexe-cloud.tenantServices
      )
    ))
    tenant.system.build.toplevel
  ]
  ++ config.systemd.services.lexe-cloud-hostd.path;

  # `first`: the programs, shared objects and caches (icons, MIME,
  # GSettings schemas, fontconfig) of the container's systemd and packages but
  # its applications, and the keymaps Xvnc compiles. `then`: the other files
  # of the kinds a start reads, in the roots' closure: files at a store
  # path's top (units, scripts, caches), programs, libraries and their data
  # but Python's and what only builds use, configuration, of `share` what
  # the desktop reads as it starts, and the kernel's module indexes.
  # `directories`: those a start looks in: each store path's top and what
  # is in it, libraries' module directories, configuration, and of `share`
  # the icon themes, fonts and services. `browser`: what the browser's first
  # start reads: its program, data files and en-US translations, and every
  # font, which its own fontconfig, unable to use NixOS's font caches, reads
  # in full at its first start in a home.
  #
  # The first pass keeps its own, narrower roots on purpose. A first pass
  # over the whole closure's programs slows a start beside it by seconds,
  # where this one doesn't; why isn't known.
  reads =
    pkgs.runCommand "lexe-cloud-tenant-start-reads"
      {
        __structuredAttrs = true;
        exportReferencesGraph.graph = roots;
        inherit roots;
        applications = packages.right;
        nativeBuildInputs = [ pkgs.jq ];
      }
      ''
        # find lists a directory in its order on the builder's filesystem,
        # which differs between builders, so each list sorts what find
        # finds under each path it starts from. The paths keep the order
        # this code gives them.
        findSorted() {
          local starts=$1 start
          shift
          for start in $starts; do find "$start" "$@" | LC_ALL=C sort; done
        }

        mkdir "$out"
        findSorted "$(< ${
          pkgs.closureInfo { rootPaths = [ tenant.systemd.package ] ++ packages.wrong; }
        }/store-paths)" -type f \( \
          -path '*/bin/*' -o -path '*/libexec/*' -o -name '*.so' -o -name '*.so.*' \
          -o -name '*.cache' -o -name '*.compiled' -o -path '*/share/X11/xkb/*' \
          \) > "$out/first"

        # The roots' closure, breadth first, without what only the
        # applications reach.
        jq -r '
          (.graph | map({key: .path, value: .references}) | from_entries) as $refs
          | (.applications | map({key: ., value: true}) | from_entries) as $cut
          | def reach($seen; $front):
              if $front == [] then []
              else
                ([$front[] | $refs[.][]] | unique
                  | map(select($seen[.] == null and $cut[.] == null))) as $next
                | $front + reach($seen + ($next | map({key: ., value: true}) | from_entries); $next)
              end;
            reach(.roots | map({key: ., value: true}) | from_entries; .roots | unique)[]
        ' "$NIX_ATTRS_JSON_FILE" > paths

        share='applications|backgrounds|dbus-1|desktop-directories|fontconfig|glib-2.0|gsettings-schemas|gvfs|mime|polkit-1|systemd|themes|thumbnailers|X11|xfce4|xfwm4|xkeyboard-config-2|zoneinfo'
        findSorted "$(< paths)" -regextype posix-extended -type f \( \
            -regex '/nix/store/[^/]+(/[^/]+)?' \
            -o -regex '/nix/store/[^/]+/(bin|sbin|libexec|etc|example)/.*' \
            -o \( -regex '/nix/store/[^/]+/lib/.*' \
              ! -regex '/nix/store/[^/]+/lib/(python3[^/]*|pkgconfig|cmake)/.*' \
              ! -name '*.a' ! -name '*.la' \) \
            -o -regex "/nix/store/[^/]+/share/($share)/.*" \
            -o -regex '/nix/store/[^/]+/share/icons/[^/]+/(index\.theme|icon-theme\.cache)' \
          \) > kinds
        # The kernel's module indexes, which modprobe reads as a start loads
        # what its volumes and network need.
        printf '%s\n' ${config.system.modulesTree}/lib/modules/*/modules.*.bin >> kinds
        grep -vxFf "$out/first" kinds > "$out/then"

        findSorted "$(< paths)" -regextype posix-extended -type d \( \
            -regex '/nix/store/[^/]+(/[^/]+)?' \
            -o -regex '/nix/store/[^/]+/lib/[^/]+(/[^/]+)?' \
            -o -regex '/nix/store/[^/]+/(etc|lib/systemd|share/(applications|dbus-1|fontconfig|fonts|gvfs|icons|pixmaps|polkit-1|systemd|thumbnailers|xfce4))(/.*)?' \
          \) > "$out/directories"

        dir=${browser}/opt/brave.com/brave
        findSorted $dir -maxdepth 1 -type f \( -name brave -o -name chrome_crashpad_handler \
            -o -name '*.pak' -o -name '*.dat' -o -name '*.bin' \) > "$out/browser"
        echo $dir/locales/en-US.pak >> "$out/browser"
        findSorted "${toString tenant.fonts.packages}" -path '*/share/fonts/*' -type f >> "$out/browser"

        mb() { tr '\n' '\0' < "$1" | du -cmL --apparent-size --files0-from=- | tail -1 | cut -f 1; }
        echo "$(wc -l < "$out/browser") files, $(mb "$out/browser") MB" > "$out/browser-summary"
        echo "$(wc -l < "$out/first") store files, $(mb "$out/first") MB" > "$out/first-summary"
        echo "$(wc -l < "$out/then") more, $(mb "$out/then") MB, and $(wc -l < "$out/directories") directories" > "$out/then-summary"
      '';
in
{
  # Skip the warm-up when the container has no browser, as in some tests.
  systemd.services.lexe-cloud-warm-store = lib.mkIf (tenants != [ ] && browser != null) {
    description = "Read what a container's start reads from the store";
    wantedBy = [ "multi-user.target" ];
    after = [ "lexe-cloud-hostd.service" ];
    serviceConfig = {
      Type = "exec";
      Nice = 19;
      CPUSchedulingPolicy = "idle";
      IOSchedulingClass = "idle";
      StandardOutput = "journal+console";
    };
    # It starts once hostd listens: hostd accepts the connection and drops
    # it, as it does every loopback peer's.
    script = ''
      until (exec 3<>/dev/tcp/127.0.0.1/7443) 2>/dev/null; do sleep 1; done
      start=$SECONDS
      # The browser's files, by one reader beside the first pass.
      (
        while read -r f; do dd if="$f" of=/dev/null bs=1M status=none; done < ${reads}/browser
        echo "lexe-cloud: warmed the browser, $(< ${reads}/browser-summary), in $((SECONDS - start)) s"
      ) &
      xargs -d '\n' -n 64 -P 8 cat < ${reads}/first > /dev/null
      first=$((SECONDS - start))
      wait
      xargs -d '\n' -n 64 -P 2 cat < ${reads}/then > /dev/null
      xargs -d '\n' -n 64 -P 2 ls -f < ${reads}/directories > /dev/null
      echo "lexe-cloud: warmed $(< ${reads}/first-summary), in $first s, then $(< ${reads}/then-summary), in $((SECONDS - start)) s in all"
    '';
  };
}
