//! A log on disk, the release log ([`LogDir`]) or the KMS log
//! ([`KmsLogDir`]): the static files of [tlog-tiles], served as they are.
//!
//! - `checkpoint`: the signed checkpoint and its witness cosignatures.
//! - `tile/<L>/<N>[.p/<W>]`: Merkle tree tiles of up to 256 hashes. Level 0
//!   holds the leaf hashes; each hash on level `L` is the root of a full tile
//!   on level `L - 1`.
//! - `tile/entries/<N>[.p/<W>]`: the entries themselves, each prefixed with its
//!   length as a big-endian `u16`.
//! - `reports/<sha256>`: the KMS log's reports, which its entries name by hash
//!   ([`KmsLogDir::add_report`]).
//!
//! A partial tile, `W` hashes wide, stays beside the full tile that later
//! supersedes it, since clients may hold a checkpoint that needs it.
//!
//! [tlog-tiles]: https://c2sp.org/tlog-tiles

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
use lexe_byte_array::ByteArray;
use lexe_cloud_attest::log::verify_note_signature;
use lexe_cloud_core::{
    kms_log::{HostReport, KmsLogEntry, report_hash},
    log::{
        Checkpoint, Entry, InclusionProof, LogEntry, LogEvent, Note,
        NoteSignature, ReleaseProof, SignedEntry, SignedNote, empty_root,
        leaf_hash,
    },
    measure::Sha256Digest,
    release::ImageRelease,
};
use lexe_crypto::ed25519;

use crate::{merkle, sign};

/// Hashes or entries in a full tile.
pub(crate) const TILE_WIDTH: u64 = 256;

/// A log of entries `E`, read from its directory.
pub struct TileLog<E> {
    dir: PathBuf,
    checkpoint: Checkpoint,
    /// The checkpoint note as served, cosignatures included.
    note: SignedNote,
    /// Each entry as signed and as parsed.
    entries: Vec<(SignedNote, E)>,
    /// The hashes in the level 0 tiles.
    leaves: Vec<Sha256Digest>,
}

/// The release log.
pub type LogDir = TileLog<LogEntry>;

/// The KMS log, and its reports.
pub type KmsLogDir = TileLog<KmsLogEntry>;

impl<E: Entry> TileLog<E> {
    /// Creates an empty log named `origin` in `dir`, which must be empty or
    /// not exist.
    pub fn init(
        dir: &Path,
        origin: &str,
        log_key: &ed25519::KeyPair,
    ) -> anyhow::Result<Self> {
        let is_empty = match fs::read_dir(dir) {
            Ok(mut entries) => entries.next().is_none(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => true,
            Err(e) =>
                return Err(e).context("Failed to read the log directory"),
        };
        ensure!(is_empty, "{} is not empty", dir.display());

        let checkpoint = Checkpoint {
            origin: origin.to_owned(),
            tree_size: 0,
            root_hash: empty_root(),
        };
        let note = sign::sign_checkpoint(&checkpoint, log_key)
            .with_context(|| format!("Invalid origin {origin:?}"))?;
        let log = Self {
            dir: dir.to_owned(),
            checkpoint,
            note,
            entries: Vec::new(),
            leaves: Vec::new(),
        };
        log.write("checkpoint", log.note.as_str().as_bytes())?;
        Ok(log)
    }

    /// Reads the log in `dir`, without checking it (see [`Self::check`]).
    pub fn open(dir: &Path) -> anyhow::Result<Self> {
        let note = String::from_utf8(read(dir, "checkpoint")?)
            .context("Checkpoint is not UTF-8")?;
        let note =
            SignedNote::try_from(note).context("Malformed checkpoint")?;
        let checkpoint = Checkpoint::parse(note.parse().text)
            .context("Malformed checkpoint")?;

        let mut entries = Vec::new();
        let mut leaves = Vec::new();
        for (index, width) in tiles(0, checkpoint.tree_size) {
            let bundle = read(dir, &tile_path("entries", index, width))?;
            entries.extend(parse_bundle(&bundle, width)?);

            let tile = read(dir, &tile_path("0", index, width))?;
            ensure!(
                tile.len() as u64 == width * 32,
                "Tile {index} is malformed"
            );
            let hashes =
                tile.chunks_exact(32).map(Sha256Digest::try_from_slice);
            leaves.extend(hashes.map(|hash| hash.expect("32 bytes")));
        }

        Ok(Self {
            dir: dir.to_owned(),
            checkpoint,
            note,
            entries,
            leaves,
        })
    }

    /// Checks that `log_key` signed the checkpoint and that the tiles and
    /// entries agree with it.
    pub fn check(&self, log_key: &ed25519::PublicKey) -> anyhow::Result<()> {
        let origin = &self.checkpoint.origin;
        let signed = verify_note_signature(&self.note.parse(), origin, log_key);
        ensure!(
            signed == Some(true),
            "Checkpoint is not signed by this log key"
        );

        let leaves = self.entries.iter().map(|(entry, _)| leaf_hash_of(entry));
        for (index, (leaf, tiled)) in leaves.zip(&self.leaves).enumerate() {
            ensure!(leaf == *tiled, "Entry {index} does not match its tile");
        }
        ensure!(
            merkle::root(&self.leaves) == self.checkpoint.root_hash,
            "Tiles do not match the checkpoint"
        );
        Ok(())
    }

    /// Adds witness cosignature lines to the checkpoint, replacing earlier
    /// ones from the same keys.
    pub fn add_cosignatures(&mut self, lines: &str) -> anyhow::Result<()> {
        let Note { text, signatures } = self.note.parse();
        let cosigned = SignedNote::try_from(format!("{text}\n{lines}"))
            .context("Malformed cosignatures")?;
        let added = cosigned.parse().signatures;
        let origin = &self.checkpoint.origin;
        let from_log = added.iter().any(|new| new.name == origin);
        ensure!(!from_log, "A cosignature claims to be the log's");

        let replaced = |old: &NoteSignature<'_>| {
            added
                .iter()
                .any(|new| (new.name, new.key_id) == (old.name, old.key_id))
        };
        let kept = signatures.into_iter().filter(|old| !replaced(old));
        let signatures = kept.chain(added.iter().cloned()).collect::<Vec<_>>();
        let note = SignedNote::new(text, &signatures)
            .context("Too many cosignatures")?;

        self.write("checkpoint", note.as_str().as_bytes())?;
        self.note = note;
        Ok(())
    }

    pub fn checkpoint(&self) -> &Checkpoint {
        &self.checkpoint
    }

    /// The checkpoint note as served.
    pub fn note(&self) -> &SignedNote {
        &self.note
    }

    /// The tree's leaf hashes.
    pub fn leaves(&self) -> &[Sha256Digest] {
        &self.leaves
    }

    /// Every entry, in log order, as signed and as parsed. Only [`Self::check`]
    /// ties them to the checkpoint; nothing here checks their signatures.
    pub fn entries(&self) -> &[(SignedNote, E)] {
        &self.entries
    }

    /// Signs `entry` with `entry_key` and appends it, then signs the new
    /// checkpoint with `log_key`. Returns its index.
    pub(crate) fn append(
        &mut self,
        entry: E,
        entry_key: &ed25519::KeyPair,
        log_key: &ed25519::KeyPair,
    ) -> anyhow::Result<u64> {
        // Never extend a log that is not what its checkpoint says.
        self.check(log_key.public_key())?;

        let signed = sign::sign_leaf(&entry, entry_key);
        let length = signed.as_str().len();
        ensure!(
            length <= usize::from(u16::MAX),
            "Entry is {length} bytes long"
        );
        let index = self.entries.len() as u64;
        self.leaves.push(leaf_hash_of(&signed));
        self.entries.push((signed, entry));

        // Tiles first, so the checkpoint never names a tree without them.
        self.write_tiles(index, index + 1)?;
        let checkpoint = Checkpoint {
            tree_size: index + 1,
            root_hash: merkle::root(&self.leaves),
            ..self.checkpoint.clone()
        };
        let note = sign::sign_checkpoint(&checkpoint, log_key)?;
        self.write("checkpoint", note.as_str().as_bytes())?;
        self.checkpoint = checkpoint;
        self.note = note;
        Ok(index)
    }

    /// Writes the entry bundles and tiles that change as the tree grows from
    /// `old_size` to `new_size`.
    fn write_tiles(&self, old_size: u64, new_size: u64) -> anyhow::Result<()> {
        for (index, width) in tiles(old_size, new_size) {
            let start = (index * TILE_WIDTH) as usize;
            let range = start..start + width as usize;

            let mut bundle = Vec::new();
            for (entry, _) in &self.entries[range.clone()] {
                let entry = entry.as_str().as_bytes();
                let length = u16::try_from(entry.len()).expect("Checked");
                bundle.extend_from_slice(&length.to_be_bytes());
                bundle.extend_from_slice(entry);
            }
            self.write(&tile_path("entries", index, width), &bundle)?;

            let tile = self.leaves[range].iter().flat_map(|h| h.to_array());
            let tile = tile.collect::<Vec<_>>();
            self.write(&tile_path("0", index, width), &tile)?;
        }

        // Hash `i` on level `L` is the root of the `span = 256^L` leaves
        // from `i * span`.
        let (mut level, mut span) = (1, TILE_WIDTH);
        while span <= new_size {
            for (index, width) in tiles(old_size / span, new_size / span) {
                let hashes = (index * TILE_WIDTH..).take(width as usize);
                let tile = hashes
                    .map(|i| (i * span) as usize..((i + 1) * span) as usize)
                    .flat_map(|leaves| {
                        merkle::root(&self.leaves[leaves]).to_array()
                    })
                    .collect::<Vec<_>>();
                self.write(
                    &tile_path(&level.to_string(), index, width),
                    &tile,
                )?;
            }
            let Some(next) = span.checked_mul(TILE_WIDTH) else {
                break;
            };
            (level, span) = (level + 1, next);
        }
        Ok(())
    }

    /// Writes the file at `path` in the log directory atomically.
    fn write(&self, path: &str, contents: &[u8]) -> anyhow::Result<()> {
        let path = self.dir.join(path);
        let parent = path.parent().expect("Has a parent");
        fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create {}", parent.display())
        })?;
        let temp = path.with_extension("tmp");
        fs::write(&temp, contents)
            .and_then(|()| fs::rename(&temp, &path))
            .with_context(|| format!("Failed to write {}", path.display()))
    }
}

impl LogDir {
    /// Appends release `version` of `image`. Versions must increase along
    /// the log, so that "older" means the same in versions and in the log.
    pub fn append_release(
        &mut self,
        version: semver::Version,
        image: ImageRelease,
        published_at: u64,
        release_key: &ed25519::KeyPair,
        log_key: &ed25519::KeyPair,
    ) -> anyhow::Result<u64> {
        if let Some(newest) = self.releases().map(|(_, v, _)| v).max() {
            ensure!(
                version > *newest,
                "Release {version} is not newer than {newest}, already logged"
            );
        }
        let event = LogEvent::Release { version, image };
        let entry = LogEntry {
            published_at,
            event,
        };
        self.append(entry, release_key, log_key)
    }

    /// Appends a revocation of the logged image `image_id`.
    pub fn revoke(
        &mut self,
        image_id: Sha256Digest,
        reason: String,
        published_at: u64,
        release_key: &ed25519::KeyPair,
        log_key: &ed25519::KeyPair,
    ) -> anyhow::Result<u64> {
        let logged = self
            .releases()
            .any(|(_, _, image)| image.image_id == image_id);
        ensure!(logged, "Image {image_id} is not in the log");
        let revoked =
            self.revocations().any(|(_, revoked)| revoked == image_id);
        ensure!(!revoked, "Image {image_id} is already revoked");
        let event = LogEvent::Revocation { image_id, reason };
        let entry = LogEntry {
            published_at,
            event,
        };
        self.append(entry, release_key, log_key)
    }

    /// The proof that the entry at `index` is in the checkpoint's tree.
    pub fn prove(&self, index: u64) -> ReleaseProof {
        let (entry, _) = &self.entries[index as usize];
        let hashes = merkle::inclusion_proof(&self.leaves, index as usize);
        ReleaseProof {
            entry: SignedEntry(entry.clone()),
            proof: InclusionProof {
                leaf_index: index,
                hashes,
            },
            checkpoint: self.note.clone(),
        }
    }

    /// Every release: its index, version and image.
    pub fn releases(
        &self,
    ) -> impl Iterator<Item = (u64, &semver::Version, &ImageRelease)> {
        self.events().filter_map(|(index, event)| match event {
            LogEvent::Release { version, image } =>
                Some((index, version, image)),
            LogEvent::Revocation { .. } => None,
        })
    }

    /// Every revocation: its index and the image it revokes.
    pub fn revocations(&self) -> impl Iterator<Item = (u64, Sha256Digest)> {
        self.events().filter_map(|(index, event)| match event {
            LogEvent::Revocation { image_id, .. } => Some((index, *image_id)),
            LogEvent::Release { .. } => None,
        })
    }

    fn events(&self) -> impl Iterator<Item = (u64, &LogEvent)> {
        let events = self.entries.iter().map(|(_, entry)| &entry.event);
        (0..).zip(events)
    }
}

impl KmsLogDir {
    /// Signs `entry` with the log's key, which signs its checkpoints too,
    /// and appends it. Returns its index.
    pub fn record(
        &mut self,
        entry: KmsLogEntry,
        log_key: &ed25519::KeyPair,
    ) -> anyhow::Result<u64> {
        self.append(entry, log_key, log_key)
    }

    /// Stores a report's file under its hash, unless it is stored already,
    /// and returns the hash. Refuses one over [`HostReport::MAX_FILE_LEN`].
    pub fn add_report(&self, file: &[u8]) -> anyhow::Result<Sha256Digest> {
        check_report_len(file)?;
        let hash = report_hash(file);
        let path = report_path(&hash);
        if !self.dir.join(&path).exists() {
            self.write(&path, file)?;
        }
        Ok(hash)
    }

    /// The report file named `hash`, which must hash to it and be no larger
    /// than [`HostReport::MAX_FILE_LEN`].
    pub fn report(&self, hash: &Sha256Digest) -> anyhow::Result<Vec<u8>> {
        let file = read(&self.dir, &report_path(hash))?;
        check_report_len(&file)?;
        ensure!(
            report_hash(&file) == *hash,
            "Report {hash} does not hash to its name"
        );
        Ok(file)
    }
}

/// The KMS log's report file named `hash`, in its directory.
pub fn report_path(hash: &Sha256Digest) -> String {
    format!("reports/{hash}")
}

/// Fails if a report's file is over [`HostReport::MAX_FILE_LEN`].
fn check_report_len(file: &[u8]) -> anyhow::Result<()> {
    let (len, max) = (file.len(), HostReport::MAX_FILE_LEN);
    ensure!(len <= max, "Report is {len} bytes, more than {max}");
    Ok(())
}

/// The files besides the checkpoint that [`TileLog::open`] reads from a log
/// of `tree_size` entries: its entry bundles and level 0 tiles.
pub fn leaf_tiles(tree_size: u64) -> impl Iterator<Item = String> {
    tiles(0, tree_size).flat_map(|(index, width)| {
        [
            tile_path("entries", index, width),
            tile_path("0", index, width),
        ]
    })
}

/// The tiles holding hashes `start..end` of a level that has `end` hashes,
/// as (index, width) pairs.
fn tiles(start: u64, end: u64) -> impl Iterator<Item = (u64, u64)> {
    let indices = if start < end {
        start / TILE_WIDTH..end.div_ceil(TILE_WIDTH)
    } else {
        0..0
    };
    indices
        .map(move |index| (index, (end - index * TILE_WIDTH).min(TILE_WIDTH)))
}

/// The path of tile `index` on `level` (a number, or `entries`), `width`
/// hashes wide. The index is written in 3-digit groups, all but the last
/// prefixed with `x`: 1234067 is `x001/x234/067`.
fn tile_path(level: &str, index: u64, width: u64) -> String {
    let mut groups = vec![format!("{:03}", index % 1000)];
    let mut rest = index / 1000;
    while rest > 0 {
        groups.push(format!("x{:03}", rest % 1000));
        rest /= 1000;
    }
    groups.reverse();
    let index = groups.join("/");
    if width == TILE_WIDTH {
        format!("tile/{level}/{index}")
    } else {
        format!("tile/{level}/{index}.p/{width}")
    }
}

/// Parses an entry bundle of `width` entries.
fn parse_bundle<E: Entry>(
    bundle: &[u8],
    width: u64,
) -> anyhow::Result<Vec<(SignedNote, E)>> {
    let mut entries = Vec::new();
    let mut rest = bundle;
    while let Some((length, tail)) = rest.split_first_chunk::<2>() {
        let length = usize::from(u16::from_be_bytes(*length));
        ensure!(tail.len() >= length, "Truncated entry bundle");
        let (entry, tail) = tail.split_at(length);
        rest = tail;

        let note =
            String::from_utf8(entry.to_vec()).context("Entry is not UTF-8")?;
        let note = SignedNote::try_from(note).context("Malformed entry")?;
        let entry = serde_json::from_str(note.parse().text)
            .context("Malformed entry")?;
        entries.push((note, entry));
    }
    ensure!(
        rest.is_empty() && entries.len() as u64 == width,
        "Malformed entry bundle"
    );
    Ok(entries)
}

fn leaf_hash_of(entry: &SignedNote) -> Sha256Digest {
    leaf_hash(entry.as_str().as_bytes())
}

fn read(dir: &Path, path: &str) -> anyhow::Result<Vec<u8>> {
    let path = dir.join(path);
    fs::read(&path)
        .with_context(|| format!("Failed to read {}", path.display()))
}

#[cfg(test)]
mod test {
    use lexe_cloud_core::{
        kms::{CertKey, KmsHostId},
        kms_log::KmsLogEvent,
        measure::AzureCvmMeasurements,
    };

    use super::*;

    #[test]
    fn tile_paths_match_spec() {
        assert_eq!(tile_path("0", 1234067, 256), "tile/0/x001/x234/067");
        assert_eq!(tile_path("0", 0, 112), "tile/0/000.p/112");
        assert_eq!(tile_path("entries", 1000, 1), "tile/entries/x001/000.p/1");
    }

    /// The spec's example: a tree of 70,000 leaves has 273 full level 0
    /// tiles and one of width 112, a full level 1 tile and one of width 17,
    /// and a level 2 tile of width 1.
    #[test]
    fn tile_widths_match_spec() {
        let level0 = tiles(0, 70_000).collect::<Vec<_>>();
        assert_eq!(level0.len(), 274);
        assert!(level0[..273].iter().all(|&(_, width)| width == 256));
        assert_eq!(level0[273], (273, 112));
        let level1 = tiles(0, 70_000 / 256).collect::<Vec<_>>();
        assert_eq!(level1, [(0, 256), (1, 17)]);
        let level2 = tiles(0, 70_000 / 65_536).collect::<Vec<_>>();
        assert_eq!(level2, [(0, 1)]);

        // Growing by one rewrites only the last tile.
        assert_eq!(tiles(300, 301).collect::<Vec<_>>(), [(1, 45)]);
        assert_eq!(tiles(255, 256).collect::<Vec<_>>(), [(0, 256)]);
        assert_eq!(tiles(256, 256).count(), 0);
    }

    fn image(id: u8) -> ImageRelease {
        ImageRelease {
            image_id: Sha256Digest::new([id; 32]),
            revision: "0".repeat(40),
            release_date: "2026-11-07".to_owned(),
            release_url: String::new(),
            debug: false,
            azure_cvm: Some(AzureCvmMeasurements {
                pcr4: Sha256Digest::new([4; 32]),
                pcr9: Sha256Digest::new([9; 32]),
                pcr11: Sha256Digest::new([11; 32]),
            }),
            tdx: None,
        }
    }

    /// A log grown past a full tile reads back as written, with its level 1
    /// tile.
    #[test]
    fn log_round_trips_through_its_directory() {
        let dir = tempfile::tempdir().unwrap();
        let (log_key, release_key) =
            (ed25519::KeyPair::for_test(1), ed25519::KeyPair::for_test(2));
        let mut log =
            LogDir::init(dir.path(), "example.com/log", &log_key).unwrap();
        for patch in 0..300 {
            let version = semver::Version::new(0, 1, patch);
            let image = image(patch as u8);
            log.append_release(version, image, patch, &release_key, &log_key)
                .unwrap();
        }
        let image_id = Sha256Digest::new([7; 32]);
        let reason = "test".to_owned();
        log.revoke(image_id, reason, 300, &release_key, &log_key)
            .unwrap();

        let reopened = LogDir::open(dir.path()).unwrap();
        reopened.check(log_key.public_key()).unwrap();
        assert_eq!(reopened.checkpoint(), log.checkpoint());
        assert_eq!(reopened.note(), log.note());
        assert_eq!(reopened.leaves(), log.leaves());
        assert_eq!(
            reopened.revocations().collect::<Vec<_>>(),
            [(300, image_id)]
        );

        // Level 1 holds the full level 0 tile's root.
        let level1 = read(dir.path(), "tile/1/000.p/1").unwrap();
        assert_eq!(level1, merkle::root(&log.leaves()[..256]).to_array());
        let other_key = ed25519::KeyPair::for_test(3);
        assert!(reopened.check(other_key.public_key()).is_err());
    }

    #[test]
    fn appends_are_checked() {
        let dir = tempfile::tempdir().unwrap();
        let (log_key, release_key) =
            (ed25519::KeyPair::for_test(1), ed25519::KeyPair::for_test(2));
        let mut log =
            LogDir::init(dir.path(), "example.com/log", &log_key).unwrap();
        let v010 = semver::Version::new(0, 1, 0);
        log.append_release(v010.clone(), image(1), 0, &release_key, &log_key)
            .unwrap();

        // Versions increase, revocations name a logged image once, and only
        // the log key extends the log.
        let err = log
            .append_release(v010, image(2), 0, &release_key, &log_key)
            .unwrap_err();
        assert!(err.to_string().contains("not newer"), "{err}");
        let unknown = Sha256Digest::new([2; 32]);
        let reason = || "test".to_owned();
        assert!(
            log.revoke(unknown, reason(), 0, &release_key, &log_key)
                .is_err()
        );
        let logged = Sha256Digest::new([1; 32]);
        log.revoke(logged, reason(), 0, &release_key, &log_key)
            .unwrap();
        assert!(
            log.revoke(logged, reason(), 0, &release_key, &log_key)
                .is_err()
        );
        let v020 = semver::Version::new(0, 2, 0);
        let other_key = ed25519::KeyPair::for_test(3);
        assert!(
            log.append_release(v020, image(3), 0, &release_key, &other_key)
                .is_err()
        );

        assert!(LogDir::init(dir.path(), "example.com/log", &log_key).is_err());
        let empty = tempfile::tempdir().unwrap();
        assert!(LogDir::init(empty.path(), "example log", &log_key).is_err());
    }

    /// The KMS log reads back as written, and its reports by their hashes.
    #[test]
    fn kms_log_round_trips_with_its_reports() {
        let dir = tempfile::tempdir().unwrap();
        let key = ed25519::KeyPair::for_test(1);
        let origin = "example.com/kms-log";
        let mut log = KmsLogDir::init(dir.path(), origin, &key).unwrap();
        let hash = log.add_report(b"report").unwrap();
        assert_eq!(log.add_report(b"report").unwrap(), hash);
        let entry = KmsLogEntry {
            recorded_at: 1,
            event: KmsLogEvent::KmsHost {
                host: KmsHostId {
                    cert_key: CertKey::from_array([1; 65]),
                    vm: Sha256Digest::new([2; 32]),
                },
                release: semver::Version::new(0, 1, 0),
                report: hash,
            },
        };
        assert_eq!(log.record(entry.clone(), &key).unwrap(), 0);

        let reopened = KmsLogDir::open(dir.path()).unwrap();
        reopened.check(key.public_key()).unwrap();
        assert_eq!(reopened.entries()[0].1, entry);
        assert_eq!(reopened.report(&hash).unwrap(), b"report");

        // A file that doesn't hash to its name is no report, and the KMS
        // log is no release log.
        fs::write(dir.path().join(report_path(&hash)), b"other").unwrap();
        assert!(reopened.report(&hash).is_err());
        assert!(LogDir::open(dir.path()).is_err());

        // A report over the limit is neither stored nor read.
        let large = vec![b'a'; HostReport::MAX_FILE_LEN + 1];
        assert!(log.add_report(&large).is_err());
        let hash = report_hash(&large);
        fs::write(dir.path().join(report_path(&hash)), &large).unwrap();
        let err = reopened.report(&hash).unwrap_err();
        assert!(err.to_string().contains("more than"), "{err:#}");
    }
}
