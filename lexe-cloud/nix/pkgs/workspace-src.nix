# The public Cargo workspace (`../../..`), as `lexe-cloud-hostd` and
# `lexebot` build from it: its manifest, its lockfile and its crates, and
# `extraFiles`, by their paths from the workspace's root, that a package's
# crates compile in. The source holds nothing else, so editing the Nix
# files rebuilds neither.
{
  lib,
  extraFiles ? [ ],
}:
let
  root = ../../..;
  members = (lib.importTOML (root + "/Cargo.toml")).workspace.members;
in
lib.fileset.toSource {
  inherit root;
  fileset = lib.fileset.unions (
    map (path: root + "/${path}") (
      [
        "Cargo.toml"
        "Cargo.lock"
      ]
      ++ members
      ++ extraFiles
    )
  );
}
