# `lexe-cloud`, lexe.cloud's CLI, from the public Cargo workspace
# (`../workspace-src.nix`). Each container runs its browser service
# (`lexe-cloud browser serve`, `../../modules/tenant.nix`).
{ callPackage, rustPlatform }:
rustPlatform.buildRustPackage {
  pname = "lexe-cloud-client";
  version = "0.0.0";

  # With what the CLI compiles in: the policies of lexe.cloud's own sites'
  # release logs, and its skill.
  src = callPackage ../workspace-src.nix {
    extraFiles = [
      "lexe-cloud/nix/hosts/prod-log-policy.json"
      "lexe-cloud/nix/hosts/staging-log-policy.json"
      "skills/lexe-browser/SKILL.md"
    ];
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
