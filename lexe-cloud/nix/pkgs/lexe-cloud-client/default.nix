# `lexe-cloud`, lexe.cloud's CLI, from its crates of the public Cargo
# workspace (`../workspace-src.nix`). Each container runs its browser service
# (`lexe-cloud browser serve`, `../../modules/tenant.nix`).
{ callPackage, rustPlatform }:
let
  # The members it compiles, which
  # `cargo tree -p lexe-cloud-client --offline -e normal,build` lists with
  # their paths; and what the CLI compiles in: the policies of lexe.cloud's
  # own sites' release logs, and its skill.
  src = callPackage ../workspace-src.nix {
    crates = [
      "lexe-cloud/attest"
      "lexe-cloud/browser"
      "lexe-cloud/client"
      "lexe-cloud/core"
    ];
    extraFiles = [
      "lexe-cloud/nix/hosts/prod-log-policy.json"
      "lexe-cloud/nix/hosts/staging-log-policy.json"
      "skills/lexe-browser/SKILL.md"
    ];
  };
in
rustPlatform.buildRustPackage {
  pname = "lexe-cloud-client";
  version = "0.0.0";

  inherit src;
  postPatch = src.stubs;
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
