# The public Cargo workspace (`../../..`), as `lexe-cloud-hostd` and
# `lexebot` build from it: its manifest, its lockfile and its crates. The
# source holds nothing else, so editing the Nix files rebuilds neither.
{ lib }:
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
    )
  );
}
