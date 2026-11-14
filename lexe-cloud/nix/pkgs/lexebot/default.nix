# `lexebot`, lexe.bot's home daemon, from lexe.bot's public Cargo workspace
# beside this one (`../lexe-bot`), whose crates depend on this workspace's
# `attest` and `core`. One binary: the image runs it as the tenant service
# `lexe-bot` (`lexebot run`) and as each tenant's tool server
# (`lexebot computer`).
{ lib, rustPlatform }:
let
  public = ../../../..;
in
rustPlatform.buildRustPackage {
  pname = "lexebot";
  version = "0.0.0";

  src = lib.fileset.toSource {
    root = public;
    fileset = lib.fileset.unions [
      (public + "/lexe-bot/Cargo.toml")
      (public + "/lexe-bot/Cargo.lock")
      (public + "/lexe-bot/agent")
      (public + "/lexe-bot/client")
      (public + "/lexe-bot/core")
      (public + "/lexe-bot/lexebot")
      (public + "/lexe-bot/wasm")
      (public + "/lexe-cloud/Cargo.toml")
      (public + "/lexe-cloud/attest")
      (public + "/lexe-cloud/core")
    ];
  };
  sourceRoot = "source/lexe-bot";
  cargoLock.lockFile = public + "/lexe-bot/Cargo.lock";
  cargoBuildFlags = [
    "--package=lexebot"
    "--bin=lexebot"
  ];
  # The workspace's CI runs the tests (`just lexe-bot public cargo-test`).
  doCheck = false;

  meta = {
    description = "lexe.bot: the home daemon, and its tool server";
    mainProgram = "lexebot";
  };
}
