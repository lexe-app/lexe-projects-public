# `lexebot`, lexe.bot's home daemon, from lexe.bot's public Cargo workspace
# beside this one (`../lexe-bot`), whose crates depend on this workspace's
# `attest` and `core`. One binary: the image runs it as the tenant service
# `lexe-bot` (`lexebot run`) and as each tenant's tool server
# (`lexebot computer`).
#
# Beside it is `tinfoil-proxy`, the image's own derivation, which a machine
# home runs to check the model's enclave, with its licences, source and
# patch.
{
  callPackage,
  lib,
  rustPlatform,
}:
let
  public = ../../../..;
  tinfoil-proxy = callPackage ../tinfoil-proxy { };
  proxyVersion = tinfoil-proxy.version;
  proxySource = builtins.toFile "tinfoil-proxy.SOURCE" ''
    tinfoil-proxy ${proxyVersion}, built from
    https://github.com/tinfoilsh/tinfoil-proxy at tag v${proxyVersion},
    commit ${tinfoil-proxy.src.rev}, with the Go modules its go.sum pins,
    and tinfoil-proxy.patch, which refuses requests from web pages.
    tinfoil-proxy.LICENSE holds its licence, Apache-2.0, then each module's.
    Its verifier, github.com/tinfoilsh/tinfoil-go/verifier, is
    AGPL-3.0-or-later.
  '';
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

  # `lexebot` runs the `tinfoil-proxy` beside its executable.
  postInstall = ''
    ln -s ${lib.getExe tinfoil-proxy} $out/bin/tinfoil-proxy
    cp ${proxySource} $out/bin/tinfoil-proxy.SOURCE
    cp ${../tinfoil-proxy/refuse-web-pages.patch} $out/bin/tinfoil-proxy.patch
    modules=${tinfoil-proxy.goModules}
    {
      cat ${tinfoil-proxy.src}/LICENSE
      find "$modules" -type f ! -name '*.go' \
        \( -iname 'LICENSE*' -o -iname 'COPYING*' -o -iname 'NOTICE*' \) |
        sort | while read -r file; do
        printf '\n==== %s ====\n\n' "''${file#"$modules"/}"
        cat "$file"
      done
    } > $out/bin/tinfoil-proxy.LICENSE
  '';

  meta = {
    description = "lexe.bot: the home daemon, and its tool server";
    mainProgram = "lexebot";
  };
}
