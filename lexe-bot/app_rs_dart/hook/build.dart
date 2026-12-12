// Builds `lexe-bot/app-rs` with Cargo for the platform that Flutter builds
// for, `flutter test`'s host included, and bundles it as the code asset that
// the bindings in `lib/ffi/` load. Flutter runs it again only once a file it
// was built from has changed.

import 'dart:io' show File, Platform, Process;

import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

/// The cargo-ndk that builds for Android, as the Lexe app pins it.
const String cargoNdkVersion = "4.1.2";

Future<void> main(List<String> args) => build(args, (input, output) async {
  if (!input.config.buildCodeAssets) return;
  final code = input.config.code;
  // The app's Cargo workspace, which builds into its `target/`.
  final workspace = input.packageRoot.resolve("../app-rs/");
  // The directory over every local crate that the library is built from:
  // the workspace's, and the clients' core, which it takes by path.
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
  // The runner whitelists the hook's environment: Xcode's `SDKROOT` stays out.
  final environment = {
    // Keeps the build machine's paths out of the library. Cargo splits these
    // flags at 0x1f rather than at spaces, so a path may have spaces. rustc
    // applies the last prefix that matches, so the root's comes after that
    // of the home directory, which may contain it.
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
      // cargo-ndk sets up the NDK's linker, and its C compiler for the
      // crates that build C. The NDK is that of Flutter's C compiler,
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
      // cc-rs leaves the macOS SDK to the C compiler's default, which GitHub's
      // macOS runners lack outside Xcode's environment.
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

/// The Rust target that `code` builds for.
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
      "Want cargo-ndk $cargoNdkVersion, not \"$version\": "
      "cargo install --force --locked --version=$cargoNdkVersion cargo-ndk",
    );
  }
}

/// Runs `executable` in `dir`, and gives its standard output, or fails with
/// all its output if it fails.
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

/// What the library was built from: each file that Cargo's dep-info file
/// `depInfo` lists, the manifest of each local crate under `crates` among
/// them, whose features count too, and the lockfile of `workspace`.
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
