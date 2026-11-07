# `lexe-cloud-hostd`, the daemon in the host image, from this flake's own
# Cargo workspace. The source holds only the workspace's crates, so editing
# the Nix files does not rebuild it.
{ lib, rustPlatform }:
rustPlatform.buildRustPackage {
  pname = "lexe-cloud-hostd";
  version = "0.0.0";

  src = lib.fileset.toSource {
    root = ../../..;
    fileset = lib.fileset.unions [
      ../../../Cargo.toml
      ../../../Cargo.lock
      ../../../attest
      ../../../client
      ../../../core
      ../../../hostd
      ../../../log
      ../../../wasm
    ];
  };
  cargoLock.lockFile = ../../../Cargo.lock;
  cargoBuildFlags = [ "--package=lexe-cloud-hostd" ];
  cargoTestFlags = [ "--package=lexe-cloud-hostd" ];

  meta = {
    description = "lexe.cloud: the daemon inside a host image";
    mainProgram = "lexe-cloud-hostd";
  };
}
