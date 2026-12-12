//! The client's secrets, in the platform's own store rather than the
//! database: the keychain on iOS, the login keychain on macOS in a build
//! signed for release, on Android a file per secret in the app's data,
//! which no other app can read, and on Windows such files, each sealed with
//! DPAPI for the Windows user. The device's own secret stays on the device:
//! it doesn't migrate on iOS, the login keychain doesn't sync, Android's
//! backup rules, in `app/android/app/src/main/res/xml`, leave it out, and on
//! Windows the app's data is in the local profile, which doesn't roam.

// Elsewhere, only the tests use the stores.
#![cfg_attr(
    not(any(
        target_os = "ios",
        target_os = "android",
        target_os = "macos",
        target_os = "windows"
    )),
    allow(dead_code)
)]

use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use lexe_bot_client::platform::{
    BoxFuture, PlatformError,
    native::{NativePlatform, SecretStore},
};
use tokio::runtime::Handle;
#[cfg(any(target_os = "ios", test))]
use tracing::info;

/// The platform of a client of `env`, such as `staging`, which keeps what
/// the device holds in `data_dir`, and its secrets in the keychain.
#[cfg(target_os = "ios")]
pub(crate) fn open(
    runtime: Handle,
    env: &str,
    data_dir: &Path,
    _mac_keychain: bool,
) -> Result<NativePlatform, PlatformError> {
    let keychain = keychain::Keychain::of_app(env);
    let secrets = Secrets::of_install(runtime.clone(), keychain, data_dir)?;
    NativePlatform::open(runtime, data_dir, Some(Arc::new(secrets)))
}

/// The platform of a client of `env`, such as `staging`, which keeps what
/// the device holds in `data_dir`, and its secrets in files there.
#[cfg(target_os = "android")]
pub(crate) fn open(
    runtime: Handle,
    _env: &str,
    data_dir: &Path,
    _mac_keychain: bool,
) -> Result<NativePlatform, PlatformError> {
    let dir = data_dir.join(files::DIR);
    let secrets = Secrets::new(runtime.clone(), files::Files { dir });
    NativePlatform::open(runtime, data_dir, Some(Arc::new(secrets)))
}

/// The platform of a client of `env`, such as `staging`, which keeps what
/// the device holds in `data_dir`, and its secrets in the login keychain if
/// `mac_keychain`, else in the database. To the keychain, each build signed
/// ad hoc is a new program, which it would ask the user's password to let
/// in, so only a build signed for release sets `mac_keychain`.
#[cfg(target_os = "macos")]
pub(crate) fn open(
    runtime: Handle,
    env: &str,
    data_dir: &Path,
    mac_keychain: bool,
) -> Result<NativePlatform, PlatformError> {
    match mac_keychain {
        true => moved_into(runtime, keychain::Keychain::of_app(env), data_dir),
        false => NativePlatform::open(runtime, data_dir, None),
    }
}

/// The platform of a client of `env`, such as `staging`, which keeps what
/// the device holds in `data_dir`, and its secrets in files there, sealed
/// for the Windows user.
#[cfg(target_os = "windows")]
pub(crate) fn open(
    runtime: Handle,
    env: &str,
    data_dir: &Path,
    _mac_keychain: bool,
) -> Result<NativePlatform, PlatformError> {
    moved_into(runtime, dpapi::Dpapi::of_app(env, data_dir), data_dir)
}

/// The platform of a client that keeps what the device holds in `data_dir`,
/// and its secrets in the database.
#[cfg(not(any(
    target_os = "ios",
    target_os = "android",
    target_os = "macos",
    target_os = "windows"
)))]
pub(crate) fn open(
    runtime: Handle,
    _env: &str,
    data_dir: &Path,
    _mac_keychain: bool,
) -> Result<NativePlatform, PlatformError> {
    NativePlatform::open(runtime, data_dir, None)
}

/// A platform that keeps what the device holds in `data_dir`, and its
/// secrets in `backend`, as [`NativePlatform::open_moving_into`] opens it.
/// Blocks, so it mustn't run on `runtime`.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn moved_into<B: Backend>(
    runtime: Handle,
    backend: B,
    data_dir: &Path,
) -> Result<NativePlatform, PlatformError> {
    let secrets = Arc::new(Secrets::new(runtime.clone(), backend));
    let open =
        NativePlatform::open_moving_into(runtime.clone(), data_dir, secrets);
    runtime.block_on(open)
}

/// Where a [`Secrets`] keeps them. Its calls block, and never overlap.
trait Backend: Send + 'static {
    fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, PlatformError>;
    fn set(&mut self, key: &str, value: &[u8]) -> Result<(), PlatformError>;
    /// Deletes `key`, if it is kept.
    fn delete(&mut self, key: &str) -> Result<(), PlatformError>;
    /// Deletes every key kept.
    fn clear(&mut self) -> Result<(), PlatformError>;
}

/// A [`SecretStore`] over a [`Backend`], whose calls it runs one at a time,
/// off the runtime's workers.
struct Secrets<B> {
    runtime: Handle,
    backend: Arc<Mutex<B>>,
    /// Counts the clears: a store asked for before one isn't done after it.
    clears: Arc<AtomicU64>,
}

impl<B: Backend> Secrets<B> {
    /// The core's database in the data directory, as
    /// [`NativePlatform::open`] names it.
    #[cfg(any(target_os = "ios", test))]
    const DATABASE: &str = "lexe-bot.sqlite";

    fn new(runtime: Handle, backend: B) -> Self {
        Self {
            runtime,
            backend: Arc::new(Mutex::new(backend)),
            clears: Arc::default(),
        }
    }

    /// Secrets of the install whose data is in `data_dir`, in a `backend`
    /// that outlives it, as the keychain outlives an uninstall.
    ///
    /// The core keeps the secrets with the database, and clears both
    /// together. So a new install, which has no database yet, first clears
    /// what an earlier one left. [`NativePlatform::open`] makes the database
    /// and takes the store this returns, so dying in between only clears
    /// again.
    #[cfg(any(target_os = "ios", test))]
    fn of_install(
        runtime: Handle,
        mut backend: B,
        data_dir: &Path,
    ) -> Result<Self, PlatformError> {
        let database = data_dir.join(Self::DATABASE);
        if !database.try_exists().map_err(storage)? {
            backend.clear()?;
            info!("Cleared the secrets of an earlier install");
        }
        Ok(Self::new(runtime, backend))
    }

    /// Runs `job` holding the backend, on a blocking thread.
    fn run<T: Send + 'static>(
        &self,
        job: impl FnOnce(&mut B) -> Result<T, PlatformError> + Send + 'static,
    ) -> BoxFuture<'static, Result<T, PlatformError>> {
        let runtime = self.runtime.clone();
        let backend = self.backend.clone();
        Box::pin(async move {
            runtime
                .spawn_blocking(move || {
                    job(&mut backend.lock().expect("Not poisoned"))
                })
                .await
                .expect("A backend's call doesn't panic")
        })
    }
}

impl<B: Backend> SecretStore for Secrets<B> {
    fn load(
        &self,
        key: String,
    ) -> BoxFuture<'static, Result<Option<Vec<u8>>, PlatformError>> {
        self.run(move |backend| backend.get(&key))
    }

    fn store(
        &self,
        key: String,
        value: Option<Vec<u8>>,
    ) -> BoxFuture<'static, Result<(), PlatformError>> {
        let asked = self.clears.load(Ordering::SeqCst);
        let clears = self.clears.clone();
        self.run(move |backend| {
            // Checked holding the backend, so no clear comes between this
            // and the write.
            if clears.load(Ordering::SeqCst) != asked {
                let error = "The secrets were cleared meanwhile";
                return Err(PlatformError::Storage(error.to_owned()));
            }
            match value {
                Some(value) => backend.set(&key, &value),
                None => backend.delete(&key),
            }
        })
    }

    fn clear(&self) -> BoxFuture<'static, Result<(), PlatformError>> {
        let clears = self.clears.clone();
        self.run(move |backend| {
            clears.fetch_add(1, Ordering::SeqCst);
            backend.clear()
        })
    }
}

fn storage(error: impl std::fmt::Display) -> PlatformError {
    PlatformError::Storage(error.to_string())
}

/// The keychain, whose generic passwords of one service are the secrets,
/// each under its key as the account.
///
/// On iOS they take the default accessibility,
/// `kSecAttrAccessibleWhenUnlocked`, which doesn't bind them to the device,
/// so encrypted backups carry them to another. The device's own,
/// [`DEVICE_SECRET`](lexe_bot_client::platform::DEVICE_SECRET), is instead
/// `…ThisDeviceOnly`.
///
/// On macOS they are in the login keychain, a file-based keychain, which
/// SecItem calls reach unless asked for the data protection keychain.
/// Accessibilities and iCloud sync belong to the data protection keychain
/// alone (Apple's TN3137), so here every secret is plain, and none leaves
/// the Mac but in a copy of the keychain's file, as in a backup.
#[cfg(any(target_os = "ios", target_os = "macos"))]
mod keychain {
    use lexe_bot_client::platform::DEVICE_SECRET;
    use security_framework::{
        access_control::{ProtectionMode, SecAccessControl},
        base::Error,
        item::{ItemClass, ItemSearchOptions},
        passwords::{self, PasswordOptions},
    };

    use super::*;

    /// `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;

    pub(super) struct Keychain {
        pub service: String,
    }

    impl Keychain {
        /// The app's, of `env`, such as `staging`, apart from any other
        /// env's app on the same device.
        pub fn of_app(env: &str) -> Self {
            let service = format!("bot.lexe.app.{env}");
            Self { service }
        }
    }

    impl Backend for Keychain {
        fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, PlatformError> {
            match passwords::get_generic_password(&self.service, key) {
                Ok(value) => Ok(Some(value)),
                Err(e) if e.code() == NOT_FOUND => Ok(None),
                Err(e) => Err(storage(e)),
            }
        }

        fn set(
            &mut self,
            key: &str,
            value: &[u8],
        ) -> Result<(), PlatformError> {
            if cfg!(target_os = "macos") || key != DEVICE_SECRET {
                return passwords::set_generic_password(
                    &self.service,
                    key,
                    value,
                )
                .map_err(storage);
            }
            // An item takes its accessibility as it is added, so any older
            // item goes first.
            self.delete(key)?;
            let protection =
                ProtectionMode::AccessibleWhenUnlockedThisDeviceOnly;
            let access =
                SecAccessControl::create_with_protection(Some(protection), 0)
                    .map_err(storage)?;
            let mut options =
                PasswordOptions::new_generic_password(&self.service, key);
            options.set_access_control(access);
            passwords::set_generic_password_options(value, options)
                .map_err(storage)
        }

        fn delete(&mut self, key: &str) -> Result<(), PlatformError> {
            found(passwords::delete_generic_password(&self.service, key))
        }

        fn clear(&mut self) -> Result<(), PlatformError> {
            // On iOS a delete takes every item that matches, but on macOS
            // the login keychain's takes one, so delete until none is left.
            loop {
                let deleted = ItemSearchOptions::new()
                    .class(ItemClass::generic_password())
                    .service(&self.service)
                    .delete();
                match deleted {
                    Ok(()) => (),
                    Err(e) if e.code() == NOT_FOUND => return Ok(()),
                    Err(e) => return Err(storage(e)),
                }
            }
        }
    }

    /// `result`, where none found is done.
    fn found(result: Result<(), Error>) -> Result<(), PlatformError> {
        match result {
            Err(e) if e.code() != NOT_FOUND => Err(storage(e)),
            _ => Ok(()),
        }
    }
}

/// A directory of files, a secret each, named by its key, which only the
/// app's user can read.
#[cfg(any(target_os = "android", target_os = "windows", test))]
mod files {
    use std::{fs, io, io::Write, path::PathBuf};

    use super::*;

    /// The secrets' directory, in the app's files directory, as the backup
    /// rules name it.
    pub(super) const DIR: &str = "secrets";

    pub(super) struct Files {
        pub dir: PathBuf,
    }

    impl Files {
        /// The file that keeps `key`. The core's keys are plain names, such
        /// as `seed`, and a key of anything but ASCII letters, digits, `_`
        /// and `-`, which only a damaged database could hold, is an error.
        /// So no file lands outside the directory, and no key names another
        /// key's temporary file.
        fn path(&self, key: &str) -> Result<PathBuf, PlatformError> {
            let plain = key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
            if key.is_empty() || !plain {
                let error = format!("The key {key:?} isn't a plain name");
                return Err(PlatformError::Storage(error));
            }
            Ok(self.dir.join(key))
        }
    }

    impl Backend for Files {
        fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, PlatformError> {
            match fs::read(self.path(key)?) {
                Ok(value) => Ok(Some(value)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(storage(e)),
            }
        }

        fn set(
            &mut self,
            key: &str,
            value: &[u8],
        ) -> Result<(), PlatformError> {
            // Written aside, then renamed over the old, so a crash leaves one
            // or the other whole.
            let path = self.path(key)?;
            let new = path.with_extension("new");
            let write = || -> io::Result<()> {
                private_dir(&self.dir)?;
                let mut file = private_file(&new)?;
                file.write_all(value)?;
                file.sync_all()?;
                fs::rename(&new, &path)
            };
            write().map_err(storage)
        }

        fn delete(&mut self, key: &str) -> Result<(), PlatformError> {
            found(fs::remove_file(self.path(key)?))
        }

        fn clear(&mut self) -> Result<(), PlatformError> {
            found(fs::remove_dir_all(&self.dir))
        }
    }

    /// `result`, where none found is done.
    fn found(result: io::Result<()>) -> Result<(), PlatformError> {
        match result {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(storage(e)),
            _ => Ok(()),
        }
    }

    fn private_dir(dir: &Path) -> io::Result<()> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)
    }

    fn private_file(path: &Path) -> io::Result<fs::File> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path)
    }
}

/// [`files::Files`] whose files each hold a secret, framed with its
/// [`check`], as DPAPI protects it for the Windows user: the blob that
/// `CryptProtectData` returns, whole. Only the programs that user runs can
/// unprotect it.
#[cfg(target_os = "windows")]
mod dpapi {
    use std::{io, ptr, slice};

    use secrecy::Zeroize;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
            CryptUnprotectData,
        },
    };

    use super::*;

    pub(super) struct Dpapi {
        files: files::Files,
        /// DPAPI's "optional entropy": a blob unprotects only with the
        /// entropy that protected it.
        entropy: Vec<u8>,
    }

    enum Crypt {
        Protect,
        Unprotect,
    }

    impl Dpapi {
        /// The app's, of `env`, such as `staging`, for its data in
        /// `data_dir`. The entropy names the store, its version and `env`,
        /// so one env's app can't unprotect another's secrets.
        pub fn of_app(env: &str, data_dir: &Path) -> Self {
            let dir = data_dir.join(files::DIR);
            let entropy = format!("bot.lexe.app.{env}/secrets/v1");
            Self {
                files: files::Files { dir },
                entropy: entropy.into_bytes(),
            }
        }

        /// `data`, protected or unprotected for the Windows user. What
        /// Windows returns is wiped before it is freed, so that no secret
        /// it unprotected stays in freed memory.
        fn crypt(&self, crypt: Crypt, data: &[u8]) -> io::Result<Vec<u8>> {
            let input = blob(data)?;
            let entropy = blob(&self.entropy)?;
            let mut output = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            let flags = CRYPTPROTECT_UI_FORBIDDEN;
            // SAFETY: `input` and `entropy` point at the `cbData` bytes of
            // `data` and `self.entropy`, which outlive the call and which it
            // only reads. `output` is ours for it to fill. The description,
            // the reserved argument and the prompt may each be null.
            let done = unsafe {
                match crypt {
                    Crypt::Protect => CryptProtectData(
                        &input,
                        ptr::null(),
                        &entropy,
                        ptr::null(),
                        ptr::null(),
                        flags,
                        &mut output,
                    ),
                    Crypt::Unprotect => CryptUnprotectData(
                        &input,
                        ptr::null_mut(),
                        &entropy,
                        ptr::null(),
                        ptr::null(),
                        flags,
                        &mut output,
                    ),
                }
            };
            if done == 0 {
                return Err(io::Error::last_os_error());
            }
            if output.pbData.is_null() {
                return Ok(Vec::new());
            }

            // SAFETY: Having succeeded, the call pointed `output` at
            // `cbData` bytes that Windows allocated with `LocalAlloc` for us
            // alone, so they are ours to read, wipe and free, once.
            unsafe {
                let len = output.cbData as usize;
                let bytes = slice::from_raw_parts_mut(output.pbData, len);
                let copy = bytes.to_vec();
                bytes.zeroize();
                LocalFree(output.pbData.cast());
                Ok(copy)
            }
        }
    }

    impl Backend for Dpapi {
        fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, PlatformError> {
            let Some(sealed) = self.files.get(key)? else {
                return Ok(None);
            };
            let framed = self.crypt(Crypt::Unprotect, &sealed);
            let framed = framed.map_err(|e| check::unopened(key, &e))?;
            check::unframe(key, framed).map(Some)
        }

        fn set(
            &mut self,
            key: &str,
            value: &[u8],
        ) -> Result<(), PlatformError> {
            let mut framed = check::frame(key, value);
            let sealed = self.crypt(Crypt::Protect, &framed);
            framed.zeroize();
            let sealed =
                sealed.map_err(|e| storage(format!("DPAPI refused: {e}")))?;
            self.files.set(key, &sealed)
        }

        fn delete(&mut self, key: &str) -> Result<(), PlatformError> {
            self.files.delete(key)
        }

        fn clear(&mut self) -> Result<(), PlatformError> {
            self.files.clear()
        }
    }

    /// DPAPI's view of `data`, which the calls above only read.
    fn blob(data: &[u8]) -> io::Result<CRYPT_INTEGER_BLOB> {
        let len = u32::try_from(data.len()).map_err(io::Error::other)?;
        Ok(CRYPT_INTEGER_BLOB {
            cbData: len,
            pbData: data.as_ptr().cast_mut(),
        })
    }
}

/// The check that each secret is sealed with: its value is followed by a
/// SHA-256 digest of it under its key. DPAPI may open a damaged blob to
/// other bytes, and a secret's file copied over another key's opens under
/// the wrong key, so either fails the check.
#[cfg(any(target_os = "windows", test))]
mod check {
    use std::fmt::Display;

    use lexe_sha256::sha256;
    use secrecy::Zeroize;

    use super::*;

    /// What the digest is of, and the check's version.
    const DOMAIN: &[u8] = b"lexe.bot/app/secret-check/v1";

    /// `value`, followed by its digest under `key`.
    pub(super) fn frame(key: &str, value: &[u8]) -> Vec<u8> {
        [value, digest(key, value).as_ref()].concat()
    }

    /// The value that `framed` holds, if it is followed by its digest under
    /// `key`. Otherwise `framed` is wiped, and an error.
    pub(super) fn unframe(
        key: &str,
        mut framed: Vec<u8>,
    ) -> Result<Vec<u8>, PlatformError> {
        let checked = framed.split_last_chunk().is_some_and(|(value, sum)| {
            sha256::Hash::new(*sum) == digest(key, value)
        });
        if !checked {
            framed.zeroize();
            return Err(unopened(key, &"it fails its check"));
        }
        framed.truncate(framed.len() - sha256::HASH_LEN);
        Ok(framed)
    }

    /// The error of `key`'s secret, kept but not opened, for `why`.
    pub(super) fn unopened(key: &str, why: &dyn Display) -> PlatformError {
        storage(format!("The secret {key} does not open: {why}"))
    }

    fn digest(key: &str, value: &[u8]) -> sha256::Hash {
        sha256::digest_many(&[DOMAIN, key.as_bytes(), &[0], value])
    }
}

#[cfg(test)]
mod test {
    use std::collections::HashMap;

    use lexe_bot_client::platform::{DEVICE_SECRET, Platform};

    use super::*;

    /// Secrets in memory.
    #[derive(Default)]
    struct Memory(HashMap<String, Vec<u8>>);

    impl Backend for Memory {
        fn get(&mut self, key: &str) -> Result<Option<Vec<u8>>, PlatformError> {
            Ok(self.0.get(key).cloned())
        }

        fn set(
            &mut self,
            key: &str,
            value: &[u8],
        ) -> Result<(), PlatformError> {
            self.0.insert(key.to_owned(), value.to_vec());
            Ok(())
        }

        fn delete(&mut self, key: &str) -> Result<(), PlatformError> {
            self.0.remove(key);
            Ok(())
        }

        fn clear(&mut self) -> Result<(), PlatformError> {
            self.0.clear();
            Ok(())
        }
    }

    /// The keychain while the phone is locked, which refuses every call.
    struct Locked;

    impl Locked {
        fn refused<T>() -> Result<T, PlatformError> {
            let error = "User interaction is not allowed.".to_owned();
            Err(PlatformError::Storage(error))
        }
    }

    impl Backend for Locked {
        fn get(&mut self, _: &str) -> Result<Option<Vec<u8>>, PlatformError> {
            Self::refused()
        }

        fn set(&mut self, _: &str, _: &[u8]) -> Result<(), PlatformError> {
            Self::refused()
        }

        fn delete(&mut self, _: &str) -> Result<(), PlatformError> {
            Self::refused()
        }

        fn clear(&mut self) -> Result<(), PlatformError> {
            Self::refused()
        }
    }

    /// Stores, overwrites and deletes a key, then clears every key.
    async fn keeps_and_clears(store: &dyn SecretStore) {
        let key = |key: &str| key.to_owned();
        assert_eq!(store.load(key("seed")).await.unwrap(), None);

        store.store(key("seed"), Some(vec![1])).await.unwrap();
        store.store(key("seed"), Some(vec![2])).await.unwrap();
        assert_eq!(store.load(key("seed")).await.unwrap(), Some(vec![2]));
        store.store(key("seed"), None).await.unwrap();
        store.store(key("seed"), None).await.unwrap();
        assert_eq!(store.load(key("seed")).await.unwrap(), None);

        store.store(key("seed"), Some(vec![3])).await.unwrap();
        store.store(key("device"), Some(vec![4])).await.unwrap();
        store.clear().await.unwrap();
        assert_eq!(store.load(key("seed")).await.unwrap(), None);
        assert_eq!(store.load(key("device")).await.unwrap(), None);
        store.clear().await.unwrap();
    }

    #[tokio::test]
    async fn keeps_and_clears_in_memory() {
        let store = Secrets::new(Handle::current(), Memory::default());
        keeps_and_clears(&store).await;
    }

    #[tokio::test]
    async fn keeps_and_clears_in_private_files() {
        let tempdir = tempfile::tempdir().unwrap();
        let dir = tempdir.path().join("secrets");
        let backend = files::Files { dir: dir.clone() };
        let store = Secrets::new(Handle::current(), backend);

        store.store("seed".to_owned(), Some(vec![1])).await.unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| {
                std::fs::metadata(path).unwrap().permissions().mode() & 0o777
            };
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&dir.join("seed")), 0o600);
        }
        store.clear().await.unwrap();

        keeps_and_clears(&store).await;
    }

    /// A key that isn't a plain name, such as a path or another key's
    /// temporary file, is an error, and no file is made, read or deleted
    /// for it, in the directory or outside it. The core's keys pass.
    #[test]
    fn files_refuse_a_key_that_is_not_a_plain_name() {
        let install = tempfile::tempdir().unwrap();
        let outside = install.path().join("x");
        std::fs::write(&outside, [9]).unwrap();
        let mut files = files::Files {
            dir: install.path().join(files::DIR),
        };

        let absolute = outside.to_str().unwrap();
        for key in ["../x", absolute, "a/b", r"a\b", "seed.new", ""] {
            assert!(files.get(key).is_err(), "{key}");
            assert!(files.set(key, &[1]).is_err(), "{key}");
            assert!(files.delete(key).is_err(), "{key}");
        }
        let names = std::fs::read_dir(install.path()).unwrap();
        let names = names.map(|entry| entry.unwrap().file_name());
        assert_eq!(names.collect::<Vec<_>>(), ["x"]);
        assert_eq!(std::fs::read(&outside).unwrap(), [9]);

        for key in [DEVICE_SECRET, "seed"] {
            files.set(key, &[1]).unwrap();
            assert_eq!(files.get(key).unwrap(), Some(vec![1]));
            files.delete(key).unwrap();
        }
    }

    /// A frame opens to its value under its own key, and a changed value or
    /// digest, a cut, or another key fails its check.
    #[test]
    fn a_frame_opens_only_as_framed() {
        let value = [7; 32];
        let framed = check::frame("seed", &value);
        assert_eq!(check::unframe("seed", framed.clone()).unwrap(), value);
        let empty = check::frame("seed", &[]);
        assert!(check::unframe("seed", empty).unwrap().is_empty());

        let flipped = |at: usize| {
            let mut framed = framed.clone();
            framed[at] ^= 1;
            framed
        };
        let digest_at = framed.len() - 1;
        let cut = framed[..31].to_vec();
        for changed in [flipped(0), flipped(digest_at), cut] {
            assert!(check::unframe("seed", changed).is_err());
        }
        assert!(check::unframe("seed", Vec::new()).is_err());
        assert!(check::unframe(DEVICE_SECRET, framed).is_err());
    }

    /// Windows' store of `env`'s app, as [`open`] makes it for the data
    /// directory `dir`.
    #[cfg(target_os = "windows")]
    fn sealed(env: &str, dir: &Path) -> Secrets<dpapi::Dpapi> {
        Secrets::new(Handle::current(), dpapi::Dpapi::of_app(env, dir))
    }

    /// Windows' store keeps, overwrites, deletes and clears. No file holds a
    /// secret as given, and a second store over the same files, as the next
    /// open makes, reads what the first kept.
    #[cfg(target_os = "windows")]
    #[tokio::test]
    async fn keeps_and_clears_sealed_for_the_user() {
        let install = tempfile::tempdir().unwrap();
        let dir = install.path();
        keeps_and_clears(&sealed("test", dir)).await;

        let seed = vec![7; 32];
        let key = || "seed".to_owned();
        let first = sealed("test", dir);
        first.store(key(), Some(seed.clone())).await.unwrap();
        let file = std::fs::read(dir.join(files::DIR).join("seed")).unwrap();
        assert!(!file.windows(seed.len()).any(|bytes| bytes == seed));
        let second = sealed("test", dir);
        assert_eq!(second.load(key()).await.unwrap(), Some(seed));
    }

    /// A blob that doesn't open, here one changed in its last byte, is an
    /// error, not a missing secret, so the core doesn't mint a device over a
    /// kept one.
    #[cfg(target_os = "windows")]
    #[tokio::test]
    async fn a_tampered_blob_is_an_error() {
        let install = tempfile::tempdir().unwrap();
        let store = sealed("test", install.path());
        store
            .store("seed".to_owned(), Some(vec![1; 32]))
            .await
            .unwrap();

        let file = install.path().join(files::DIR).join("seed");
        let mut blob = std::fs::read(&file).unwrap();
        *blob.last_mut().unwrap() ^= 1;
        std::fs::write(&file, blob).unwrap();
        assert!(store.load("seed".to_owned()).await.is_err());
    }

    /// One env's app can't unprotect another's secrets: their entropies
    /// differ.
    #[cfg(target_os = "windows")]
    #[tokio::test]
    async fn another_envs_blob_is_an_error() {
        let install = tempfile::tempdir().unwrap();
        let staging = sealed("staging", install.path());
        staging
            .store("seed".to_owned(), Some(vec![1; 32]))
            .await
            .unwrap();

        let prod = sealed("prod", install.path());
        assert!(prod.load("seed".to_owned()).await.is_err());
    }

    /// A secret's file copied over another key's opens with DPAPI, but fails
    /// the check, which binds it to its key.
    #[cfg(target_os = "windows")]
    #[tokio::test]
    async fn another_keys_blob_is_an_error() {
        let install = tempfile::tempdir().unwrap();
        let store = sealed("test", install.path());
        store
            .store("seed".to_owned(), Some(vec![1; 32]))
            .await
            .unwrap();

        let dir = install.path().join(files::DIR);
        std::fs::copy(dir.join("seed"), dir.join(DEVICE_SECRET)).unwrap();
        assert!(store.load(DEVICE_SECRET.to_owned()).await.is_err());
    }

    /// The keychain, as the app keeps it, under a service of the test's own.
    /// An iOS build runs it in a simulator, with `xcrun simctl spawn`; on
    /// macOS, see [`only_on_a_runner`].
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    #[cfg_attr(target_os = "macos", ignore = "Writes to the login keychain")]
    #[tokio::test]
    async fn keeps_and_clears_in_the_keychain() {
        only_on_a_runner();
        let service = format!("bot.lexe.app.test.{}", std::process::id());
        let backend = keychain::Keychain { service };
        let store = Secrets::new(Handle::current(), backend);
        keeps_and_clears(&store).await;
    }

    /// An earlier install leaves a device and a seed in `backend`, which
    /// keeps them apart from the data directory: a new install finds
    /// neither, and its next open keeps what it stored.
    async fn a_new_install_starts_clear<B: Backend>(backend: impl Fn() -> B) {
        let runtime = Handle::current();
        let key = |key: &str| key.to_owned();
        let mut earlier = backend();
        earlier.set("device", &[1]).unwrap();
        earlier.set("seed", &[2]).unwrap();

        let install = tempfile::tempdir().unwrap();
        let data_dir = install.path();
        let store = Secrets::of_install(runtime.clone(), backend(), data_dir);
        let store = store.unwrap();
        assert_eq!(store.load(key("device")).await.unwrap(), None);
        assert_eq!(store.load(key("seed")).await.unwrap(), None);

        // The client makes its database, and keeps a device.
        let secrets = Some(Arc::new(store) as Arc<dyn SecretStore>);
        let platform = NativePlatform::open(runtime.clone(), data_dir, secrets);
        let platform = platform.unwrap();
        platform
            .store_secret(key("device"), Some(vec![3]))
            .await
            .unwrap();
        drop(platform);

        let store = Secrets::of_install(runtime, backend(), data_dir).unwrap();
        assert_eq!(store.load(key("device")).await.unwrap(), Some(vec![3]));
        store.clear().await.unwrap();
    }

    /// Files outside the data directory, which stand in for the keychain.
    #[tokio::test]
    async fn a_new_install_starts_clear_in_files() {
        let kept = tempfile::tempdir().unwrap();
        let dir = kept.path().join("secrets");
        a_new_install_starts_clear(|| files::Files { dir: dir.clone() }).await;
    }

    /// The keychain, which outlives an uninstall, under a service of the
    /// test's own.
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    #[cfg_attr(target_os = "macos", ignore = "Writes to the login keychain")]
    #[tokio::test]
    async fn a_new_install_starts_clear_in_the_keychain() {
        only_on_a_runner();
        let pid = std::process::id();
        let service = format!("bot.lexe.app.test.install.{pid}");
        let backend = || keychain::Keychain {
            service: service.clone(),
        };
        a_new_install_starts_clear(backend).await;
    }

    /// On macOS the keychain's tests write to the login keychain, so they
    /// are ignored, and only the staging workflow runs them, with
    /// `--ignored`, on GitHub's runner, whose keychain is thrown away with
    /// it. This stops one run elsewhere by mistake before it writes.
    #[cfg(any(target_os = "ios", target_os = "macos"))]
    fn only_on_a_runner() {
        if cfg!(target_os = "macos") {
            let runner = std::env::var("GITHUB_ACTIONS");
            assert_eq!(runner.as_deref(), Ok("true"), "Not on GitHub's runner");
        }
    }

    /// A runtime of the test's own, as [`moved_into`] blocks on one.
    fn runtime() -> tokio::runtime::Runtime {
        let mut builder = tokio::runtime::Builder::new_multi_thread();
        builder.enable_all().build().unwrap()
    }

    /// The secrets that the database kept move into the store, the one that
    /// `backend` makes for the data directory. From then on the database
    /// keeps none, and a build without the store refuses it.
    fn moves_the_secrets_into<B: Backend>(backend: impl FnOnce(&Path) -> B) {
        let runtime = runtime();
        let handle = runtime.handle();
        let install = tempfile::tempdir().unwrap();
        let dir = install.path();
        let database = NativePlatform::open(handle.clone(), dir, None);
        let database = database.unwrap();
        let key = || "seed".to_owned();
        let stored = database.store_secret(key(), Some(vec![1]));
        runtime.block_on(stored).unwrap();

        let platform = moved_into(handle.clone(), backend(dir), dir);
        let platform = platform.unwrap();
        let loaded = runtime.block_on(platform.load_secret(key()));
        assert_eq!(loaded.unwrap(), Some(vec![1]));
        let left = runtime.block_on(database.load_secret(key()));
        assert_eq!(left.unwrap(), None);
        let refused = NativePlatform::open(handle.clone(), dir, None).err();
        assert_eq!(refused, Some(PlatformError::in_store()));
    }

    #[test]
    fn moves_the_secrets_into_the_store() {
        moves_the_secrets_into(|_| Memory::default());
    }

    /// A database that holds a key files refuse, which only damage could
    /// leave, doesn't move into them: the move fails, so the database keeps
    /// the secrets, as for any failed move, and the next open tries again.
    #[test]
    fn a_key_files_refuse_leaves_the_secrets_in_the_database() {
        let runtime = runtime();
        let handle = runtime.handle();
        let install = tempfile::tempdir().unwrap();
        let dir = install.path();
        let database = NativePlatform::open(handle.clone(), dir, None);
        let database = database.unwrap();
        for key in ["../x", "seed"] {
            let stored = database.store_secret(key.to_owned(), Some(vec![1]));
            runtime.block_on(stored).unwrap();
        }

        let files = files::Files {
            dir: dir.join(files::DIR),
        };
        let platform = moved_into(handle.clone(), files, dir).unwrap();
        let loaded = runtime.block_on(platform.load_secret("seed".to_owned()));
        assert_eq!(loaded.unwrap(), Some(vec![1]));
        assert!(!dir.join("x").exists());
        assert!(NativePlatform::open(handle.clone(), dir, None).is_ok());
    }

    /// Into Windows' store, as a build that gains it moves them.
    #[cfg(target_os = "windows")]
    #[test]
    fn moves_the_secrets_into_dpapi() {
        moves_the_secrets_into(|dir| dpapi::Dpapi::of_app("test", dir));
    }

    /// A keychain that refuses, as when the user denies its dialog, leaves
    /// the secrets in the database, where an earlier build kept them; and a
    /// new install, whose clear it refuses, keeps its own there.
    #[test]
    fn a_refusing_keychain_leaves_the_secrets_in_the_database() {
        let runtime = runtime();
        let handle = runtime.handle();
        let key = || "seed".to_owned();

        let install = tempfile::tempdir().unwrap();
        let dir = install.path();
        let database = NativePlatform::open(handle.clone(), dir, None);
        let stored = database.unwrap().store_secret(key(), Some(vec![1]));
        runtime.block_on(stored).unwrap();
        let platform = moved_into(handle.clone(), Locked, dir).unwrap();
        let loaded = runtime.block_on(platform.load_secret(key()));
        assert_eq!(loaded.unwrap(), Some(vec![1]));

        let new = tempfile::tempdir().unwrap();
        let platform = moved_into(handle.clone(), Locked, new.path()).unwrap();
        let stored = platform.store_secret(key(), Some(vec![2]));
        runtime.block_on(stored).unwrap();
        let loaded = runtime.block_on(platform.load_secret(key()));
        assert_eq!(loaded.unwrap(), Some(vec![2]));
    }

    /// Android's backup rules leave out the device's own secret, where the
    /// files keep it, and nothing else, so that the seed travels.
    #[test]
    fn backups_leave_out_the_device_secret() {
        let rules = [
            include_str!(
                "../../app/android/app/src/main/res/xml/backup_rules.xml"
            ),
            include_str!(
                "../../app/android/app/src/main/res/xml/data_extraction_rules.xml"
            ),
        ];
        let device = format!("{}/{DEVICE_SECRET}", files::DIR);
        let left_out = [device.clone(), format!("{device}.new")];
        for rules in rules {
            let paths = rules.split(r#"path=""#).skip(1);
            let paths = paths.map(|rest| rest.split('"').next().unwrap());
            let paths = paths.collect::<Vec<_>>();
            assert!(paths.contains(&device.as_str()), "{rules}");
            assert!(
                paths.iter().all(|path| left_out.iter().any(|p| p == path))
            );
        }
    }

    /// A read the backend refuses is an error, not a missing secret, so the
    /// core doesn't mint a device over a kept one.
    #[tokio::test]
    async fn a_refused_read_is_an_error() {
        let store = Secrets::new(Handle::current(), Locked);
        assert!(store.load("device".to_owned()).await.is_err());
    }

    /// A store asked for before a clear, but run after it, doesn't land, so
    /// an account signed out of doesn't keep its seed; one asked for after
    /// lands.
    #[tokio::test]
    async fn a_store_before_a_clear_does_not_land_after_it() {
        let store = Secrets::new(Handle::current(), Memory::default());
        let key = || "seed".to_owned();

        let before = store.store(key(), Some(vec![1]));
        store.clear().await.unwrap();
        assert!(before.await.is_err());
        assert_eq!(store.load(key()).await.unwrap(), None);

        store.store(key(), Some(vec![2])).await.unwrap();
        assert_eq!(store.load(key()).await.unwrap(), Some(vec![2]));
    }
}
