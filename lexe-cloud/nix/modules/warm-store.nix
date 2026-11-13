# Reads into the page cache, once the host is up, what a tenant's start
# reads from the store: the programs, libraries and caches of the tenant
# system, but for its applications, which a start doesn't run. A start
# pages in a few hundred MB in small reads, each waiting on the OS disk, so
# the first desktop on a host took 26 s to start and 20 more to draw, and
# the next 3 in all; read whole files, several at a time, the same take
# seconds. Nothing waits for it: it starts once hostd answers, at idle
# priority, and prints what it read to the serial console.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  # Every slot runs the same tenant system.
  tenant = (lib.head (lib.attrValues config.containers)).config;

  # The tenant's own applications, which its start doesn't run.
  applications = [
    "brave"
    "claude-code"
    "claude-code-router"
    "claude-confidential"
    "gcc-wrapper"
    "git"
    "gnumake"
    "python3"
    "vim"
  ];
  roots = [
    tenant.systemd.package
  ]
  ++ lib.filter (p: !lib.elem (lib.getName p) applications) tenant.environment.systemPackages;

  # The roots' programs, shared objects and caches (icons, MIME, GSettings
  # schemas, fontconfig), and the keymaps Xvnc compiles.
  files = pkgs.runCommand "lexe-cloud-tenant-start-files" { } ''
    find $(cat ${pkgs.closureInfo { rootPaths = roots; }}/store-paths) -type f \( \
      -path '*/bin/*' -o -path '*/libexec/*' -o -name '*.so' -o -name '*.so.*' \
      -o -name '*.cache' -o -name '*.compiled' -o -path '*/share/X11/xkb/*' \
      \) > $out
  '';
in
{
  systemd.services.lexe-cloud-warm-store = {
    description = "Read what a tenant's start reads from the store";
    wantedBy = [ "multi-user.target" ];
    after = [ "lexe-cloud-hostd.service" ];
    serviceConfig = {
      Type = "exec";
      Nice = 19;
      CPUSchedulingPolicy = "idle";
      IOSchedulingClass = "idle";
      StandardOutput = "journal+console";
    };
    script = ''
      until (exec 3<>/dev/tcp/127.0.0.1/7443) 2>/dev/null; do sleep 1; done
      start=$SECONDS
      xargs -d '\n' -n 64 -P 8 cat < ${files} > /dev/null
      mb=$(tr '\n' '\0' < ${files} | du -c -m --apparent-size --files0-from=- | tail -1 | cut -f 1)
      echo "lexe-cloud: warmed $(wc -l < ${files}) store files, $mb MB, in $((SECONDS - start)) s"
    '';
  };
}
