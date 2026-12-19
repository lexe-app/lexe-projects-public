# Reads into the page cache, once the host is up, what a container's start
# reads from the store, so that a host's first desktop starts as fast as
# its later ones. A start reads its programs and libraries, thousands of
# small files (units, configuration, themes, caches) and the directories
# it looks them up in, in small reads that each wait on the OS disk; read
# ahead of it, several at a time, the same take a fraction of the time.
# Nothing waits for it: it starts once hostd answers and prints what it
# read to the serial console.
#
# A start may run beside it, on a host booted for a wake, and nothing
# holds the warm-up back for it: the OS disk's I/O scheduler, `none`,
# ignores the unit's idle I/O class. So it reads in two passes. First the
# programs and libraries of the container's packages: big files, read
# several at once, which a start beside them does not feel. Then the rest
# of what a start reads: small files and directories, read two at a time,
# so that a start beside them, whose own reads are small, is not starved.
#
# Beside the first pass, one reader reads what the browser's first start
# reads, hundreds of MB that on a new host it would otherwise wait half a
# minute for, so that it opens within seconds even when clicked as soon as
# the desktop is drawn. A desktop starting beside it pays for those MB: on
# an OS disk that gave 45 MB/s it was drawn about 10 seconds later, on
# faster ones a few seconds at most. Read first or after the first pass,
# they cost it as much or more.
#
# What a start reads was measured, and is named here by kind, in the
# closure of what a start runs: the container's system, the host's container
# services and what hostd runs to start a container. The closure is cut at
# the container's applications, which a start doesn't run, so that what only
# they use is left out.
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
  # A host whose container has no browser, as a test's may, warms nothing.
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
