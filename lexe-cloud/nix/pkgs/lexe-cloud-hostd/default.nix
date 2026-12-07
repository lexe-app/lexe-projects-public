# `lexe-cloud-hostd`, the daemon in the host image, from the public Cargo
# workspace (`../workspace-src.nix`).
{ callPackage, rustPlatform }:
rustPlatform.buildRustPackage {
  pname = "lexe-cloud-hostd";
  version = "0.0.0";

  src = callPackage ../workspace-src.nix { };
  cargoLock.lockFile = ../../../../Cargo.lock;
  cargoBuildFlags = [ "--package=lexe-cloud-hostd" ];
  cargoTestFlags = [ "--package=lexe-cloud-hostd" ];

  meta = {
    description = "lexe.cloud: the daemon inside a host image";
    mainProgram = "lexe-cloud-hostd";
  };
}
