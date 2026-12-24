//! Tell dyld to ignore library injection variables on macOS.

use std::env;

fn main() {
    // The Keychain item trusts lexebot. Keep other programs from loading
    // code into it through DYLD_INSERT_LIBRARIES and related variables.
    // The __RESTRICT,__restrict section makes dyld ignore them, as the
    // hardened runtime does for a signed release.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!(
            "cargo::rustc-link-arg-bins=-Wl,-sectcreate,__RESTRICT,__restrict,\
             /dev/null"
        );
    }
}
