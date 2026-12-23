# `lexe-cloud-hostd`, the daemon in the host image, from its crates of the
# public Cargo workspace (`../workspace-src.nix`).
{ callPackage, rustPlatform }:
let
  # `cargo tree -p lexe-cloud-hostd --offline -e normal,build,dev` lists
  # the workspace crates used by the daemon and by the tests run at build time.
  src = callPackage ../workspace-src.nix {
    crates = [
      "lexe-cloud/attest"
      "lexe-cloud/core"
      "lexe-cloud/hostd"
      "lexe-cloud/log"
    ];
  };
in
rustPlatform.buildRustPackage {
  pname = "lexe-cloud-hostd";
  version = "0.0.0";

  inherit src;
  postPatch = src.stubs;
  cargoLock.lockFile = ../../../../Cargo.lock;
  cargoBuildFlags = [ "--package=lexe-cloud-hostd" ];
  cargoTestFlags = [ "--package=lexe-cloud-hostd" ];

  meta = {
    description = "lexe.cloud: the daemon inside a host image";
    mainProgram = "lexe-cloud-hostd";
  };
}
