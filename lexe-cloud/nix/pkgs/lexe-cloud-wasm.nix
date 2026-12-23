# Build the browser verifier in `../../wasm` and its JavaScript bindings,
# as `just frontend-wasm` does.
{
  callPackage,
  llvmPackages,
  rustPlatform,
  wasm-bindgen-cli_0_2_126,
}:
rustPlatform.buildRustPackage {
  pname = "lexe-cloud-wasm";
  version = "0.0.0";

  # The public Cargo workspace, as the host image's packages take it.
  src = callPackage ./workspace-src.nix { };
  cargoLock.lockFile = ../../../Cargo.lock;

  nativeBuildInputs = [
    # wasm32's linker.
    llvmPackages.lld
    # The CLI must be the version the workspace's `Cargo.toml` pins.
    wasm-bindgen-cli_0_2_126
  ];
  # Build ring's C code with Clang for wasm32 and an archiver that can
  # index WebAssembly objects.
  env = {
    CC_wasm32_unknown_unknown = "${llvmPackages.clang-unwrapped}/bin/clang";
    AR_wasm32_unknown_unknown = "${llvmPackages.bintools-unwrapped}/bin/llvm-ar";
  };

  buildPhase = ''
    runHook preBuild
    cargo build --release --offline --target wasm32-unknown-unknown -p lexe-cloud-wasm
    runHook postBuild
  '';
  installPhase = ''
    runHook preInstall
    wasm-bindgen --target web --out-dir $out \
      target/wasm32-unknown-unknown/release/lexe_cloud_wasm.wasm
    runHook postInstall
  '';
  doCheck = false;
}
