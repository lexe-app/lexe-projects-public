# `lexe-cloud`, lexe.cloud's CLI, from the public Cargo workspace
# (`../workspace-src.nix`). Each container runs its browser service
# (`lexe-cloud browser serve`, `../../modules/tenant.nix`).
{ callPackage, rustPlatform }:
rustPlatform.buildRustPackage {
  pname = "lexe-cloud-client";
  version = "0.0.0";

  # With what the CLI compiles in: its skill.
  src = callPackage ../workspace-src.nix {
    extraFiles = [ "skills/lexe-browser/SKILL.md" ];
  };
  cargoLock.lockFile = ../../../../Cargo.lock;
  cargoBuildFlags = [
    "--package=lexe-cloud-client"
    "--bin=lexe-cloud"
  ];
  # The workspace's CI runs the tests (`just lexe-cloud public cargo-test`).
  doCheck = false;

  meta = {
    description = "lexe.cloud: the CLI, and each container's browser service";
    mainProgram = "lexe-cloud";
  };
}
