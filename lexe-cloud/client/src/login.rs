//! Where the CLI keeps an account's root secret on this computer: a file for
//! each lexe.cloud site, which `lexe-cloud login` writes and `logout`
//! removes, and which the `browser` commands read unless given another.
//!
//! A file, not the macOS Keychain: macOS asks in a dialog before a rebuilt
//! binary reads the Keychain, and an agent running the CLI can't answer one.

use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    str,
};

use anyhow::{Context, anyhow};
use lexe_cloud_core::keys::RootSecret;
use lexe_hex::hex;
use secrecy::ExposeSecret;
use url::Url;

use crate::{home_dir, write_private};

/// What a root secret is, as an error about a given one says.
const SHAPE: &str = "a root secret is 64 hex digits, 0-9 and a-f, as \
    `keygen` writes it and the web app's Copy button gives it";

/// What a root secret's file holds, against a root secret.
#[derive(Debug, PartialEq, Eq)]
pub enum Kept {
    /// There is no file.
    Nothing,
    /// The same root secret.
    Same,
    /// Another root secret, or what isn't one.
    Other,
}

/// Where `login` keeps the root secret for lexe.cloud at `url`:
/// `<config>/lexe-cloud/<site>/root-secret`, for an account per site.
/// `<config>` is `$XDG_CONFIG_HOME` if it is absolute, else `~/.config`, on
/// macOS as on Linux; `<site>` is the URL's host, with its port if the URL
/// names one. `var` reads the environment.
pub fn default_path(
    url: &str,
    var: impl Fn(&'static str) -> Option<OsString>,
) -> anyhow::Result<PathBuf> {
    let parsed = Url::parse(url)
        .with_context(|| format!("lexe.cloud's URL is malformed: {url}"))?;
    // `.` and `..`, which the URL standard takes as hosts, name no folder.
    let host = parsed
        .host_str()
        .filter(|host| !matches!(*host, "." | ".."));
    let host =
        host.with_context(|| format!("lexe.cloud's URL names no host: {url}"))?;
    let site = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let config = match var("XDG_CONFIG_HOME").map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => dir,
        _ => home_dir(&var)?.join(".config"),
    };
    Ok(config.join("lexe-cloud").join(site).join("root-secret"))
}

/// The root secret a person gave, as `keygen` writes it: 64 hex digits, with
/// the whitespace around them trimmed. An error says what is wrong, and holds
/// nothing of what was given.
pub fn parse(given: &str) -> anyhow::Result<RootSecret> {
    let given = given.trim();
    given.parse::<RootSecret>().map_err(|_| {
        let wrong = match given.chars().count() {
            0 => "Nothing was given",
            1..64 => "What was given is too short",
            64 => "What was given has a character other than 0-9 and a-f",
            _ => "What was given is too long",
        };
        anyhow!("{wrong}: {SHAPE}")
    })
}

/// The root secret in the file at `path`, hex, as `keygen` writes it, or
/// `None` if there is no file.
pub fn read(path: &Path) -> anyhow::Result<Option<RootSecret>> {
    let Some(contents) = read_file(path)? else {
        return Ok(None);
    };
    let root_secret = from_file(&contents).with_context(|| {
        format!("Malformed root secret in {}", path.display())
    })?;
    Ok(Some(root_secret))
}

/// What the file at `path` holds, against `root_secret`.
pub fn kept(path: &Path, root_secret: &RootSecret) -> anyhow::Result<Kept> {
    let Some(contents) = read_file(path)? else {
        return Ok(Kept::Nothing);
    };
    let same = from_file(&contents).is_some_and(|kept| {
        kept.expose_secret() == root_secret.expose_secret()
    });
    Ok(match same {
        true => Kept::Same,
        false => Kept::Other,
    })
}

/// Writes `root_secret` to `path`, hex, as `keygen` does, in place of any file
/// there, as [`write_private`] writes.
pub fn write(path: &Path, root_secret: &RootSecret) -> anyhow::Result<()> {
    let hex = hex::encode(root_secret.expose_secret());
    write_private(path, format!("{hex}\n").as_bytes())
}

/// Removes the file at `path`: whether there was one.
pub fn remove(path: &Path) -> anyhow::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e)
            .with_context(|| format!("Failed to remove {}", path.display())),
    }
}

/// The file at `path`, or `None` if there is none.
fn read_file(path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) =>
            Err(e).with_context(|| format!("Failed to read {}", path.display())),
    }
}

/// The root secret a file holds, hex, as `keygen` writes it.
fn from_file(contents: &[u8]) -> Option<RootSecret> {
    str::from_utf8(contents).ok()?.trim().parse().ok()
}

#[cfg(test)]
mod test {
    use secrecy::Secret;

    use super::*;

    /// The environment that `vars` set, as `var` reads it.
    fn env<'a>(
        vars: &'a [(&str, &str)],
    ) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            let value = vars.iter().find(|(var, _)| *var == name);
            value.map(|(_, value)| OsString::from(value))
        }
    }

    /// A root secret's file is its site's, by the URL's host and any port
    /// it names, under `$XDG_CONFIG_HOME` if that is absolute, else
    /// `~/.config`.
    #[test]
    fn the_default_path_is_a_sites() {
        let home: &[_] = &[("HOME", "/h")];
        let at =
            |site: &str| format!("/h/.config/lexe-cloud/{site}/root-secret");
        let cases: [(&str, &[_], String); 7] = [
            ("https://app.lexe.cloud", home, at("app.lexe.cloud")),
            (
                "https://staging.lexe.cloud/",
                home,
                at("staging.lexe.cloud"),
            ),
            // A port the URL names, but not its scheme's own.
            ("http://127.0.0.1:3100", home, at("127.0.0.1:3100")),
            ("https://APP.lexe.cloud:443", home, at("app.lexe.cloud")),
            ("http://[::1]:3100/", home, at("[::1]:3100")),
            (
                "https://app.lexe.cloud",
                &[("HOME", "/h"), ("XDG_CONFIG_HOME", "/x")],
                "/x/lexe-cloud/app.lexe.cloud/root-secret".to_owned(),
            ),
            // A relative `$XDG_CONFIG_HOME` is ignored.
            (
                "https://app.lexe.cloud",
                &[("HOME", "/h"), ("XDG_CONFIG_HOME", "x")],
                at("app.lexe.cloud"),
            ),
        ];
        for (url, vars, expected) in cases {
            let path = default_path(url, env(vars)).unwrap();
            assert_eq!(path, Path::new(&expected), "{url} {vars:?}");
        }

        // No place without a home, nor for a URL without a host.
        let wrong: [(&str, &[_]); 6] = [
            ("https://app.lexe.cloud", &[]),
            ("https://app.lexe.cloud", &[("HOME", "")]),
            ("unix:/run/lexe-cloud", home),
            ("app.lexe.cloud", home),
            ("https://../", home),
            ("https://./", home),
        ];
        for (url, vars) in wrong {
            assert!(default_path(url, env(vars)).is_err(), "{url} {vars:?}");
        }
    }

    /// A root secret is taken as `keygen` writes it, with the whitespace
    /// around it trimmed, and an error says what is wrong with what was
    /// given, without any of it.
    #[test]
    fn a_given_secret_is_as_keygen_writes_it() {
        let hex = "0123456789abcdef".repeat(4);
        let root_secret = parse(&format!("  {hex}\n")).unwrap();
        assert_eq!(hex::encode(root_secret.expose_secret()), hex);

        let wrong = |given: &str, why: &str| {
            let error = parse(given).unwrap_err().to_string();
            assert_eq!(error, format!("{why}: {SHAPE}"));
        };
        let short = &hex[..63];
        let other = "What was given has a character other than 0-9 and a-f";
        wrong("", "Nothing was given");
        wrong(" \n", "Nothing was given");
        wrong(short, "What was given is too short");
        wrong(&format!("{hex}0"), "What was given is too long");
        wrong(&hex.to_uppercase(), other);
        wrong(&format!("{short}g"), other);
        // 64 characters, 65 bytes.
        wrong(&format!("{short}é"), other);
        wrong(&format!("{} {}", &hex[..32], &hex[32..63]), other);
    }

    /// The file holds nothing, the same root secret or another; it is written
    /// readable by its user alone, in directories made readable by them
    /// alone.
    #[test]
    fn a_kept_secret_is_the_same_or_another() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp
            .path()
            .join("config/lexe-cloud/app.lexe.cloud/root-secret");
        let [one, two] =
            [1, 2].map(|byte| RootSecret::new(Secret::new([byte; 32])));
        assert_eq!(kept(&path, &one).unwrap(), Kept::Nothing);
        assert!(read(&path).unwrap().is_none());

        write(&path, &one).unwrap();
        assert_eq!(kept(&path, &one).unwrap(), Kept::Same);
        assert_eq!(kept(&path, &two).unwrap(), Kept::Other);
        let hex = fs::read_to_string(&path).unwrap();
        assert_eq!(hex, format!("{}\n", "01".repeat(32)));
        let read_back = read(&path).unwrap().unwrap();
        assert_eq!(read_back.expose_secret(), one.expose_secret());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| {
                fs::metadata(path).unwrap().permissions().mode() & 0o777
            };
            assert_eq!(mode(&path), 0o600);
            // The site's, `lexe-cloud` and `config`.
            for dir in path.ancestors().skip(1).take(3) {
                assert_eq!(mode(dir), 0o700, "{}", dir.display());
            }
        }

        // Written over; and what isn't a root secret is another.
        write(&path, &two).unwrap();
        assert_eq!(kept(&path, &two).unwrap(), Kept::Same);
        fs::write(&path, "not a root secret").unwrap();
        assert_eq!(kept(&path, &one).unwrap(), Kept::Other);
        assert!(read(&path).is_err());
        let names = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(names, 1, "no temporary file is left");
    }

    /// The file is removed, and `remove` says whether there was one.
    #[test]
    fn remove_says_whether_there_was_a_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("root-secret");
        fs::write(&path, "x").unwrap();
        assert!(remove(&path).unwrap());
        assert!(!path.exists());
        assert!(!remove(&path).unwrap());
    }
}
