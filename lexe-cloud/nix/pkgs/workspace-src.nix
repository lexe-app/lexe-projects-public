# The public Cargo workspace (`../../..`), as a package builds from it: its
# manifest and lockfile, `crates`, the members the package compiles, and
# `extraFiles`, which they compile in, each by its path from the workspace's
# root; and of every other member, only its manifest, which Cargo reads to
# load the workspace. So a change to a crate a package doesn't compile, or to
# the Nix files, leaves the package as it was, and a release's image moves
# only with what it runs.
#
# Cargo won't load a member with no target, or without the file of a target
# its manifest names without a path. So a package runs `stubs` before Cargo
# (`postPatch = src.stubs`), which makes those files for each member taken
# as its manifest. A stub refuses to compile, so a `crates` that misses a
# crate the package compiles fails its build.
{
  lib,
  # By default, every member.
  crates ? null,
  extraFiles ? [ ],
}:
let
  root = ../../..;
  members = (lib.importTOML (root + "/Cargo.toml")).workspace.members;
  compiled = if crates == null then members else crates;
  manifestsOnly = lib.subtractLists compiled members;

  # The file of each target a member's manifest names without a path, by
  # its path from the member.
  pathlessTargets = {
    "lexe-bot/lexebot" = [
      "examples/fake-backend.rs"
      "examples/fake-search.rs"
    ];
  };
  # Of each member taken as its manifest: a library, so that it has a target,
  # and those files, by their paths from the workspace's root.
  stubFiles = lib.concatMap (
    member: map (file: "${member}/${file}") ([ "src/lib.rs" ] ++ pathlessTargets.${member} or [ ])
  ) manifestsOnly;
in
lib.fileset.toSource {
  inherit root;
  fileset = lib.fileset.unions (
    map (path: root + "/${path}") (
      [
        "Cargo.toml"
        "Cargo.lock"
      ]
      ++ compiled
      ++ map (member: "${member}/Cargo.toml") manifestsOnly
      ++ extraFiles
    )
  );
}
// {
  stubs = ''
    for file in ${lib.escapeShellArgs stubFiles}; do
      mkdir -p "$(dirname "$file")"
      echo 'compile_error!("A stub: this crate is not in `crates`");' >"$file"
    done
  '';
}
