//! Keeps other programs' code out of `lexebot` on macOS.

use std::env;

fn main() {
    // dyld loads the libraries that `DYLD_INSERT_LIBRARIES` and the like
    // name into a binary that isn't restricted, so any program of the user
    // could run its code inside `lexebot`, which the keychain's item trusts. A
    // `__RESTRICT,__restrict` section makes dyld ignore those variables, as
    // hardened runtime does for a signed release.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!(
            "cargo::rustc-link-arg-bins=-Wl,-sectcreate,__RESTRICT,__restrict,\
             /dev/null"
        );
    }
}
