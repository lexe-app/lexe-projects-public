//! Generates the Dart side of `lexe-bot/app-rs` with UniFFI's Dart generator,
//! replacing what is in `lexe-bot/app_rs_dart/lib/ffi/`. With `--check`, it
//! still regenerates the bindings, but fails if they changed. The app's `just
//! rs-codegen` and `just rs-codegen-check` run it.
//!
//! UniFFI reads what crosses from the built library, so this builds `app-rs`
//! first. There is one Dart file per crate that exports to Dart:
//! `app_rs.dart`, and `lexe_bot_client.dart` for the client's types.
//! `app-rs/uniffi.toml` configures both.

use std::{
    collections::BTreeMap,
    env::consts::{DLL_PREFIX, DLL_SUFFIX},
    fs,
    process::Command,
};

use anyhow::{Context, bail, ensure};
use camino::{Utf8Path, Utf8PathBuf};

fn main() -> anyhow::Result<()> {
    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(arg) => bail!("Unknown argument: {arg}"),
    };
    let lexe_bot = Utf8Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("The crate is in lexe-bot/")?;
    let app_rs = lexe_bot.join("app-rs");
    let out = lexe_bot.join("app_rs_dart/lib/ffi");

    let library = build_library(&app_rs)?;
    let before = read_dir(&out)?;
    if out.exists() {
        fs::remove_dir_all(&out)?;
    }
    fs::create_dir_all(&out)?;

    // The generator reads Cargo's metadata in the current directory, and
    // formats what it writes with `dart format`.
    std::env::set_current_dir(&app_rs)?;
    let config = app_rs.join("uniffi.toml");
    uniffi_dart::r#gen::generate_dart_bindings(
        // A UDL file, which library mode doesn't read.
        &config,
        Some(&config),
        Some(&out),
        &library,
        true,
    )?;
    never_inline_deep_equals(&out)?;

    if check && read_dir(&out)? != before {
        bail!(
            "The bindings were out of date: run `just rs-codegen` in the app"
        );
    }
    Ok(())
}

/// Builds `app-rs` as a shared library for this machine, and returns its
/// path.
fn build_library(app_rs: &Utf8Path) -> anyhow::Result<Utf8PathBuf> {
    let status = Command::new("cargo")
        .args(["rustc", "--lib", "--crate-type=cdylib"])
        .current_dir(app_rs)
        .status()
        .context("Failed to run cargo")?;
    ensure!(status.success(), "Building app-rs failed: {status}");

    let metadata = cargo_metadata::MetadataCommand::new()
        .current_dir(app_rs)
        .no_deps()
        .exec()?;
    let library = format!("{DLL_PREFIX}lexe_bot_app_rs{DLL_SUFFIX}");
    Ok(metadata.target_directory.join("debug").join(library))
}

/// Dart's AOT compiler (3.11.5 to 3.14.1 at least) crashes when it inlines
/// `_uniffiDeepEquals` into itself over a `Uint8List`, so this marks it never
/// to inline in `out`.
fn never_inline_deep_equals(out: &Utf8Path) -> anyhow::Result<()> {
    for entry in out.read_dir_utf8()? {
        let entry = entry?;
        let dart = fs::read_to_string(entry.path())?.replace(
            "\nbool _uniffiDeepEquals(",
            "\n@pragma(\"vm:never-inline\")\nbool _uniffiDeepEquals(",
        );
        fs::write(entry.path(), dart)?;
    }
    Ok(())
}

/// The contents of each file in `dir`, by its name; none if there is no
/// `dir`.
fn read_dir(dir: &Utf8Path) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    if !dir.exists() {
        return Ok(files);
    }
    for entry in dir.read_dir_utf8()? {
        let entry = entry?;
        files.insert(entry.file_name().to_owned(), fs::read(entry.path())?);
    }
    Ok(files)
}
