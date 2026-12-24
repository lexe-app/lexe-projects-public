// Build `../app-rs` with Cargo for Flutter's target, which is the host for
// `flutter test`. Bundle the library as a code asset for the bindings in
// `lib/ffi/`. The hook reports its file dependencies so Flutter knows when
// their changes require a rebuild.

import 'dart:io' show File, Platform, Process;

import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

/// The pinned cargo-ndk version for Android builds.
const String cargoNdkVersion = "4.1.2";

Future<void> main(List<String> args) => build(args, (input, output) async {
  if (!input.config.buildCodeAssets) return;
  final code = input.config.code;
  // Cargo writes build outputs to target/ in this workspace.
  final workspace = input.packageRoot.resolve("../app-rs/");
  // All local crates in the build are under this directory, including
  // workspace crates and the client core path dependency.
  final crates = input.packageRoot.resolve("../../");
  final target = rustTarget(code);
  // Flutter links profile and release builds, which get optimized Rust.
  final profile = input.config.linkingEnabled ? "release" : "debug";

  var command = [
    "rustc",
    "--package=lexe-bot-app-rs",
    "--lib",
    "--crate-type=cdylib",
    "--target=$target",
    if (profile == "release") "--release",
  ];
  final home =
      Platform.environment[Platform.isWindows ? "USERPROFILE" : "HOME"]!;
  final root = crates.toFilePath().replaceFirst(RegExp(r"/$"), "");
  // The runner filters the hook environment, so Xcode's SDKROOT is absent.
  final environment = {
    // Remap build machine paths in the library. Cargo splits these flags
    // at 0x1f, so paths can contain spaces. rustc uses the last matching
    // prefix. List the crate root last in case it is inside the home directory.
    "CARGO_ENCODED_RUSTFLAGS": [
      "--remap-path-prefix=$home=/home",
      "--remap-path-prefix=$root=/lexe",
    ].join("\x1f"),
    // macOS 27's dyld refuses a library, or a proc macro, that Cargo has
    // stripped ("mis-aligned LINKEDIT string pool").
    "CARGO_PROFILE_RELEASE_STRIP": "false",
    "CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_STRIP": "false",
  };
  switch (code.targetOS) {
    case OS.android:
      // cargo-ndk configures the linker and the compiler for crates that
      // build C code. Find the NDK root from Flutter's compiler path,
      // `<ndk>/toolchains/llvm/prebuilt/<host>/bin/clang`.
      await checkCargoNdk();
      final ndk = code.cCompiler!.compiler.resolve("../../../../../");
      environment["ANDROID_NDK_HOME"] = ndk.toFilePath();
      command = [
        "ndk",
        "--target=$target",
        "--platform=${code.android.targetNdkApi}",
        "--",
        ...command,
      ];
    case OS.iOS:
      environment["IPHONEOS_DEPLOYMENT_TARGET"] = "${code.iOS.targetVersion}";
    case OS.macOS:
      environment["MACOSX_DEPLOYMENT_TARGET"] = "${code.macOS.targetVersion}";
      // cc-rs relies on the C compiler's default SDK. GitHub's macOS runners
      // lack that default outside Xcode's environment, so set SDKROOT.
      final sdk = ["--sdk", "macosx", "--show-sdk-path"];
      environment["SDKROOT"] = (await run("xcrun", sdk, workspace)).trim();
  }

  await run("rustup", ["target", "add", target], workspace);
  await run("cargo", command, workspace, environment);

  final dir = workspace.resolve("target/$target/$profile/");
  final library = code.targetOS.dylibFileName("lexe_bot_app_rs");
  output.assets.code.add(
    CodeAsset(
      package: input.packageName,
      // As `../app-rs/uniffi.toml` names it for the bindings.
      name: "uniffi:lexe_bot_app_rs",
      linkMode: DynamicLoadingBundled(),
      file: dir.resolve(library),
    ),
  );
  final depInfo = dir.resolve(library.replaceFirst(RegExp(r"\.\w+$"), ".d"));
  output.dependencies.addAll(sources(depInfo, workspace, crates));
});

/// Map Flutter's target platform to a Rust target triple.
String rustTarget(CodeConfig code) =>
    switch ((code.targetOS, code.targetArchitecture)) {
      (OS.android, Architecture.arm) => "armv7-linux-androideabi",
      (OS.android, Architecture.arm64) => "aarch64-linux-android",
      (OS.android, Architecture.x64) => "x86_64-linux-android",
      (OS.iOS, Architecture.arm64) =>
        code.iOS.targetSdk == IOSSdk.iPhoneSimulator
            ? "aarch64-apple-ios-sim"
            : "aarch64-apple-ios",
      // The x86_64 simulator's target is plain iOS.
      (OS.iOS, Architecture.x64) => "x86_64-apple-ios",
      (OS.macOS, Architecture.arm64) => "aarch64-apple-darwin",
      (OS.macOS, Architecture.x64) => "x86_64-apple-darwin",
      (OS.linux, Architecture.arm64) => "aarch64-unknown-linux-gnu",
      (OS.linux, Architecture.x64) => "x86_64-unknown-linux-gnu",
      (OS.windows, Architecture.x64) => "x86_64-pc-windows-msvc",
      (final os, final arch) => throw UnsupportedError(
        "No Rust target for $os on $arch",
      ),
    };

/// Fails unless cargo-ndk is [cargoNdkVersion].
Future<void> checkCargoNdk() async {
  final result = await Process.run("cargo", ["ndk", "--version"]);
  final version = "${result.stdout}".trim();
  if (version != "cargo-ndk $cargoNdkVersion") {
    throw Exception(
      "Android builds require cargo-ndk $cargoNdkVersion. Found \"$version\". Run "
      "cargo install --force --locked --version=$cargoNdkVersion cargo-ndk",
    );
  }
}

/// Run `executable` in `dir` and return stdout on success.
/// Include stdout and stderr in the exception on failure.
Future<String> run(
  String executable,
  List<String> arguments,
  Uri dir, [
  Map<String, String>? environment,
]) async {
  final result = await Process.run(
    executable,
    arguments,
    workingDirectory: dir.toFilePath(),
    environment: environment,
  );
  if (result.exitCode != 0) {
    throw Exception(
      "$executable ${arguments.join(" ")} failed:\n"
      "${result.stdout}${result.stderr}",
    );
  }
  return "${result.stdout}";
}

/// Track files listed in Cargo's dep-info file, manifests for those files
/// under `crates`, and the workspace lockfile. Manifest changes can affect
/// the build, for example by enabling features.
Set<Uri> sources(Uri depInfo, Uri workspace, Uri crates) {
  // `<library>: <source> <source> ...`, with each space in a path escaped.
  // Unlike rustc's files under `deps/`, it lists every local crate's sources.
  final rule = File.fromUri(depInfo).readAsStringSync();
  final files = rule
      .substring(rule.indexOf(": ") + 2)
      .split(RegExp(r"(?<!\\)\s+"))
      .where((path) => path.isNotEmpty)
      .map((path) => Uri.file(path.replaceAll(r"\ ", " ")));

  final sources = {workspace.resolve("Cargo.lock"), ...files};
  for (final file in files) {
    if (!file.path.startsWith(crates.path)) continue;
    // The nearest manifest above, which may be the workspace's.
    var dir = file.resolve("./");
    while (!File.fromUri(dir.resolve("Cargo.toml")).existsSync()) {
      dir = dir.resolve("../");
    }
    sources.add(dir.resolve("Cargo.toml"));
  }
  return sources;
}
