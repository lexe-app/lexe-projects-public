//! The release log: every image release and revocation Lexe publishes, in a
//! transparency log that independent witnesses cosign (`BUILD.md` section
//! 6). A client trusts a release because it is in the log, so Lexe cannot
//! show a victim a release that the rest of the world does not see.
//!
//! The formats are C2SP's, so off-the-shelf tools and witnesses read the log:
//!
//! - [tlog-tiles]: the log is a directory of static files, and its Merkle tree
//!   hashes as in RFC 6962 ([`leaf_hash`], [`node_hash`]).
//! - [signed-note]: text signed by named keys ([`SignedNote`]).
//! - [tlog-checkpoint]: the log's tree head, a note signed by the log key
//!   ([`Checkpoint`]).
//! - [tlog-cosignature]: a witness's timestamped Ed25519 cosignature on a
//!   checkpoint ([`Cosignature`]).
//!
//! Each leaf is a [`SignedEntry`]: a [`LogEntry`]'s JSON in a note signed by
//! Lexe's release key. A [`ReleaseProof`] carries one leaf and what proves it
//! is in the log, which is all a client needs to accept a release offline.
//!
//! [tlog-tiles]: https://c2sp.org/tlog-tiles
//! [signed-note]: https://c2sp.org/signed-note
//! [tlog-checkpoint]: https://c2sp.org/tlog-checkpoint
//! [tlog-cosignature]: https://c2sp.org/tlog-cosignature

use std::{
    collections::BTreeSet,
    fmt::{self, Write},
};

use base64::{Engine, prelude::BASE64_STANDARD};
use lexe_byte_array::ByteArray;
use lexe_crypto::ed25519;
use lexe_sha256::sha256;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{measure::Sha256Digest, release::ImageRelease};

// --- Entries --- //

/// What the log records. Lexe's release key signs it ([`SignedEntry`]).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    /// When Lexe published the entry, in seconds since the Unix epoch.
    pub published_at: u64,
    pub event: LogEvent,
}

/// A release, or the withdrawal of trust in one.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // Few, and short-lived
pub enum LogEvent {
    /// An image release and the version its hosts claim. Versions increase
    /// along the log.
    Release {
        version: semver::Version,
        image: ImageRelease,
    },
    /// Lexe no longer vouches for the image `image_id`.
    Revocation {
        image_id: Sha256Digest,
        reason: String,
    },
}

/// A [`LogEntry`] signed by Lexe's release key: a signed note whose text is
/// the entry's JSON. Its bytes are one leaf of the log.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SignedEntry(pub SignedNote);

impl SignedEntry {
    /// The release key's name in the note's signature line.
    pub const KEY_NAME: &str = "lexe.cloud/release";
}

/// What a log of this format records in each leaf: JSON in a note signed
/// under [`Self::KEY_NAME`]. The release log's is [`LogEntry`], and the KMS
/// log's [`KmsLogEntry`](crate::kms_log::KmsLogEntry).
pub trait Entry: Serialize + DeserializeOwned {
    /// The name of the key that signs entries, in the note's signature line.
    const KEY_NAME: &str;
}

impl Entry for LogEntry {
    const KEY_NAME: &str = SignedEntry::KEY_NAME;
}

// --- Checkpoints --- //

/// A log's tree head: the text of a checkpoint note ([tlog-checkpoint]),
/// which the log key signs and witnesses cosign. Lexe's log writes no
/// extension lines, so this type has none.
///
/// [tlog-checkpoint]: https://c2sp.org/tlog-checkpoint
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Checkpoint {
    /// The log's name, which is also its key's name.
    pub origin: String,
    pub tree_size: u64,
    pub root_hash: Sha256Digest,
}

impl Checkpoint {
    /// The note text: origin, tree size and base64 root hash, one per line.
    pub fn to_text(&self) -> String {
        let Self {
            origin,
            tree_size,
            root_hash,
        } = self;
        let root_hash = BASE64_STANDARD.encode(root_hash);
        format!("{origin}\n{tree_size}\n{root_hash}\n")
    }

    /// Parses a note text written by [`Self::to_text`].
    pub fn parse(text: &str) -> Result<Self, NoteError> {
        let malformed = || NoteError::MalformedCheckpoint;
        let lines = text.split_terminator('\n').collect::<Vec<_>>();
        let [origin, tree_size, root_hash] = lines[..] else {
            return Err(malformed());
        };
        if !text.ends_with('\n') || !is_key_name(origin) {
            return Err(malformed());
        }
        let tree_size = parse_decimal(tree_size).ok_or_else(malformed)?;
        let root_hash = BASE64_STANDARD
            .decode(root_hash)
            .ok()
            .and_then(|bytes| Sha256Digest::try_from_vec(bytes).ok())
            .ok_or_else(malformed)?;
        Ok(Self {
            origin: origin.to_owned(),
            tree_size,
            root_hash,
        })
    }
}

/// A witness's cosignature on a checkpoint ([tlog-cosignature], Ed25519): a
/// statement that, as of `timestamp`, the checkpoint is the largest tree the
/// witness has seen and consistent with every earlier one.
///
/// [tlog-cosignature]: https://c2sp.org/tlog-cosignature
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Cosignature {
    /// When the witness cosigned, in seconds since the Unix epoch.
    pub timestamp: u64,
    pub signature: ed25519::Signature,
}

impl Cosignature {
    /// Length in a signature line, after the key ID.
    pub const LEN: usize = 8 + 64;

    /// The message a witness signs: a header, then the checkpoint text.
    pub fn message(checkpoint_text: &str, timestamp: u64) -> String {
        format!("cosignature/v1\ntime {timestamp}\n{checkpoint_text}")
    }

    /// The signature line's bytes after the key ID: the big-endian
    /// timestamp and the signature.
    pub fn to_bytes(&self) -> [u8; Self::LEN] {
        let mut bytes = [0u8; Self::LEN];
        bytes[..8].copy_from_slice(&self.timestamp.to_be_bytes());
        bytes[8..].copy_from_slice(self.signature.as_slice());
        bytes
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes = <&[u8; Self::LEN]>::try_from(bytes).ok()?;
        let (timestamp, signature) =
            bytes.split_first_chunk::<8>().expect("LEN is 8 + 64 bytes");
        Some(Self {
            timestamp: u64::from_be_bytes(*timestamp),
            signature: ed25519::Signature::try_from(signature).ok()?,
        })
    }
}

// --- Proofs --- //

/// An RFC 6962 audit path: the hashes that, with a leaf, recompute the root
/// of a tree that contains it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct InclusionProof {
    /// The leaf's position in the log.
    pub leaf_index: u64,
    /// Sibling hashes, from the leaf up.
    pub hashes: Vec<Sha256Digest>,
}

/// A logged entry and what proves it is in the log: the inclusion proof and
/// the cosigned checkpoint it leads to. What a client needs to accept one
/// release offline; revocations travel the same way.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReleaseProof {
    pub entry: SignedEntry,
    pub proof: InclusionProof,
    /// The checkpoint note, with the log's signature and the witnesses'
    /// cosignatures.
    pub checkpoint: SignedNote,
}

// --- Policy --- //

/// A client's policy for trusting a release because it is in the log: the
/// keys it accepts, and how many witnesses must vouch for a checkpoint. The
/// counterpart of the pinned [`VmPolicy`].
///
/// [`VmPolicy`]: crate::release::VmPolicy
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LogPolicy {
    /// Accept debug images. Development only.
    #[serde(default)]
    pub allow_debug: bool,
    /// The newest release this client has accepted, if any.
    pub floor: Option<Floor>,
    pub log_key: ed25519::PublicKey,
    /// The log's origin, which names its key.
    pub log_name: String,
    /// The key that signs entries.
    pub release_key: ed25519::PublicKey,
    pub witness_keys: Vec<WitnessKey>,
    /// How many distinct `witness_keys` must cosign a checkpoint.
    pub witness_threshold: usize,
}

/// A witness the client trusts: its cosigner name and Ed25519 key.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WitnessKey {
    pub name: String,
    pub key: ed25519::PublicKey,
}

/// The newest release a client has accepted and the size of the checkpoint
/// it was accepted at. Trust never rolls back: an older release, or a
/// smaller checkpoint, is rejected.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Floor {
    pub tree_size: u64,
    pub version: semver::Version,
}

// --- Notes --- //

/// A signed note ([signed-note]) as served: text ending in a newline, a
/// blank line, then one signature line per key. Always well-formed; its
/// signatures are not verified.
///
/// [signed-note]: https://c2sp.org/signed-note
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SignedNote(String);

/// A [`SignedNote`]'s parts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Note<'a> {
    /// The signed text, final newline included.
    pub text: &'a str,
    pub signatures: Vec<NoteSignature<'a>>,
}

/// One signature line: `— <name> base64(key ID || signature)`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NoteSignature<'a> {
    pub name: &'a str,
    pub key_id: KeyId,
    /// What follows the key ID: an Ed25519 signature, or a [`Cosignature`].
    pub signature: Vec<u8>,
}

/// Identifies a key in a note's signature lines: the first 4 bytes of
/// `SHA-256(name || "\n" || signature type || public key)`.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct KeyId([u8; 4]);

/// The note signature types this log uses ([signed-note]).
///
/// [signed-note]: https://c2sp.org/signed-note#signature-types
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum SignatureType {
    /// An Ed25519 signature on the note text: the log key's on checkpoints,
    /// the release key's on entries.
    Ed25519 = 0x01,
    /// A witness's [`Cosignature`].
    Cosignature = 0x04,
}

/// Why a note, or the checkpoint in one, is malformed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum NoteError {
    #[error("Note has a control character")]
    ControlCharacter,
    #[error("Note text does not end in a newline")]
    TextNotTerminated,
    #[error("Note has no signatures")]
    NoSignatures,
    #[error("Note has more than {} signatures", SignedNote::MAX_SIGNATURES)]
    TooManySignatures,
    #[error("Malformed note signature line")]
    MalformedSignature,
    #[error("Note has two signature lines from the same key")]
    DuplicateSignature,
    #[error("Malformed checkpoint")]
    MalformedCheckpoint,
}

impl SignedNote {
    /// The spec requires accepting at least 16.
    pub const MAX_SIGNATURES: usize = 32;

    /// Writes `text`, which ends in a newline, and its signature lines as a
    /// note.
    pub fn new(
        text: &str,
        signatures: &[NoteSignature<'_>],
    ) -> Result<Self, NoteError> {
        let mut note = text.to_owned();
        note.push('\n');
        for signature in signatures {
            writeln!(note, "{signature}").expect("String write");
        }
        Self::try_from(note)
    }

    /// The note's text and signature lines.
    pub fn parse(&self) -> Note<'_> {
        parse_note(&self.0).expect("Validated on construction")
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<SignedNote> for String {
    fn from(note: SignedNote) -> Self {
        note.0
    }
}

impl TryFrom<String> for SignedNote {
    type Error = NoteError;

    fn try_from(note: String) -> Result<Self, Self::Error> {
        parse_note(&note)?;
        Ok(Self(note))
    }
}

impl fmt::Display for NoteSignature<'_> {
    /// The signature line, without its newline.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            name,
            key_id,
            signature,
        } = self;
        let bytes =
            BASE64_STANDARD.encode([key_id.as_slice(), signature].concat());
        write!(f, "— {name} {bytes}")
    }
}

impl KeyId {
    /// The key ID the spec recommends, which this log always uses.
    pub fn new(
        name: &str,
        signature_type: SignatureType,
        key: &ed25519::PublicKey,
    ) -> Self {
        let inputs = [
            name.as_bytes(),
            b"\n",
            &[signature_type as u8],
            key.as_slice(),
        ];
        let hash = sha256::digest_many(&inputs).to_array();
        Self([hash[0], hash[1], hash[2], hash[3]])
    }
}

/// Splits a note into its text and signatures, rejecting anything the spec
/// forbids.
fn parse_note(note: &str) -> Result<Note<'_>, NoteError> {
    if note.chars().any(|c| c < ' ' && c != '\n') {
        return Err(NoteError::ControlCharacter);
    }

    // The text ends at the last blank line.
    let split = note.rfind("\n\n").ok_or(NoteError::TextNotTerminated)?;
    let (text, lines) = (&note[..=split], &note[split + 2..]);
    if lines.is_empty() {
        return Err(NoteError::NoSignatures);
    }
    if !lines.ends_with('\n') {
        return Err(NoteError::MalformedSignature);
    }

    let mut signatures = Vec::new();
    let mut keys = BTreeSet::new();
    for line in lines.split_terminator('\n') {
        if signatures.len() == SignedNote::MAX_SIGNATURES {
            return Err(NoteError::TooManySignatures);
        }
        let signature =
            parse_signature_line(line).ok_or(NoteError::MalformedSignature)?;
        if !keys.insert((signature.name, signature.key_id)) {
            return Err(NoteError::DuplicateSignature);
        }
        signatures.push(signature);
    }
    Ok(Note { text, signatures })
}

/// Parses `— <name> <base64(key ID || signature)>`.
fn parse_signature_line(line: &str) -> Option<NoteSignature<'_>> {
    let (name, bytes) = line.strip_prefix("— ")?.split_once(' ')?;
    if !is_key_name(name) {
        return None;
    }
    let bytes = BASE64_STANDARD.decode(bytes).ok()?;
    if bytes.len() <= 4 {
        return None;
    }
    let (key_id, signature) = bytes.split_at(4);
    Some(NoteSignature {
        name,
        key_id: KeyId::try_from_slice(key_id).ok()?,
        signature: signature.to_vec(),
    })
}

/// Key names and origins are non-empty, with no spaces or `+`.
fn is_key_name(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(|c| c.is_whitespace() || c == '+')
}

/// An ASCII decimal without extra leading zeros.
fn parse_decimal(s: &str) -> Option<u64> {
    let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits || (s.starts_with('0') && s != "0") {
        return None;
    }
    s.parse().ok()
}

// --- Merkle tree --- //

/// RFC 6962 leaf hash: `SHA-256(0x00 || data)`.
pub fn leaf_hash(data: &[u8]) -> Sha256Digest {
    let hash = sha256::digest_many(&[&[0x00], data]);
    Sha256Digest::new(hash.to_array())
}

/// RFC 6962 interior node hash: `SHA-256(0x01 || left || right)`.
pub fn node_hash(left: &Sha256Digest, right: &Sha256Digest) -> Sha256Digest {
    let inputs = [&[0x01], left.as_slice(), right.as_slice()];
    Sha256Digest::new(sha256::digest_many(&inputs).to_array())
}

/// The root of the empty tree: the SHA-256 of the empty string.
pub fn empty_root() -> Sha256Digest {
    Sha256Digest::new(sha256::digest(&[]).to_array())
}

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(KeyId, 4);
lexe_byte_array::impl_fromstr_fromhex!(KeyId, 4);
lexe_byte_array::impl_debug_display_as_hex!(KeyId);

#[cfg(test)]
mod test {
    use super::*;
    use crate::measure::AzureCvmMeasurements;

    /// The signed-note spec's example key, `example.com/foo`.
    const SPEC_VKEY_KEY: &str = "AekyeRrm56hApGFkyQR4ZCbV54Id2LKaANYcrnKv3U2k";
    const SPEC_NOTE: &str = "This is an example message.\n\n— example.com/foo \
        Uw2QOkn8srV1yJGh2VYRlL1Tnagv1YEq6TfXppzi2ONncAlTgK7Ztg1ERYNZXsYjOBH3\
        mFXmRKuwHjG1Yu72IneyaQM=\n";

    fn spec_key() -> ed25519::PublicKey {
        let bytes = BASE64_STANDARD.decode(SPEC_VKEY_KEY).unwrap();
        let (signature_type, key) = bytes.split_first().unwrap();
        assert_eq!(*signature_type, SignatureType::Ed25519 as u8);
        ed25519::PublicKey::try_from(key).unwrap()
    }

    /// The vkey `example.com/foo+530d903a+...` names its key ID.
    #[test]
    fn key_id_matches_spec() {
        let key_id =
            KeyId::new("example.com/foo", SignatureType::Ed25519, &spec_key());
        assert_eq!(key_id.to_string(), "530d903a");
    }

    #[test]
    fn spec_note_parses_and_round_trips() {
        let parsed = parse_note(SPEC_NOTE).unwrap();
        assert_eq!(parsed.text, "This is an example message.\n");
        let [signature] = &parsed.signatures[..] else {
            panic!("one signature")
        };
        assert_eq!(signature.name, "example.com/foo");
        assert_eq!(signature.key_id.to_string(), "530d903a");
        assert_eq!(signature.signature.len(), 64);

        let rebuilt = SignedNote::new(parsed.text, &parsed.signatures).unwrap();
        assert_eq!(rebuilt.as_str(), SPEC_NOTE);
    }

    #[test]
    fn malformed_notes_are_rejected() {
        let line = SPEC_NOTE.split_once("\n\n").unwrap().1;
        let cases = [
            (
                "no blank line",
                format!("text\n{line}"),
                NoteError::TextNotTerminated,
            ),
            (
                "no signatures",
                "text\n\n".to_owned(),
                NoteError::NoSignatures,
            ),
            (
                "control character",
                format!("te\tt\n\n{line}"),
                NoteError::ControlCharacter,
            ),
            (
                "unterminated",
                format!("text\n\n{}", line.trim_end()),
                NoteError::MalformedSignature,
            ),
            (
                "no em dash",
                format!("text\n\n- {}", &line[4..]),
                NoteError::MalformedSignature,
            ),
            (
                "plus in name",
                format!("text\n\n{}", line.replace("foo", "f+o")),
                NoteError::MalformedSignature,
            ),
            // `aQN=` has a nonzero trailing bit: it decodes like `aQM=`, but
            // is not canonical base64.
            (
                "non-canonical base64",
                format!("text\n\n{}", line.replace("aQM=", "aQN=")),
                NoteError::MalformedSignature,
            ),
            (
                "duplicate",
                format!("text\n\n{line}{line}"),
                NoteError::DuplicateSignature,
            ),
            (
                "too many",
                format!(
                    "text\n\n{}",
                    (0..33)
                        .map(|i| line.replace("foo", &format!("foo{i}")))
                        .collect::<String>()
                ),
                NoteError::TooManySignatures,
            ),
        ];
        for (case, note_str, expected) in cases {
            assert_eq!(parse_note(&note_str).unwrap_err(), expected, "{case}");
        }
    }

    /// The tlog-checkpoint spec's example.
    #[test]
    fn checkpoint_text_round_trips() {
        let text = "example.com/behind-the-sofa\n20852163\n\
            CsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jxq2I=\n";
        let checkpoint = Checkpoint::parse(text).unwrap();
        assert_eq!(checkpoint.origin, "example.com/behind-the-sofa");
        assert_eq!(checkpoint.tree_size, 20852163);
        assert_eq!(checkpoint.to_text(), text);

        let malformed = [
            "example.com/log\n01\nCsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jxq2I=\n",
            "example.com/log\n+1\nCsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jxq2I=\n",
            "example.com/log\n1\nCsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jxq2I=",
            "example.com/log\n1\nCsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jxq2I=\next\n",
            "example.com/log\n1\nCsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jx\n",
            "example log\n1\nCsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jxq2I=\n",
        ];
        for text in malformed {
            assert_eq!(
                Checkpoint::parse(text),
                Err(NoteError::MalformedCheckpoint),
                "{text:?}"
            );
        }
    }

    /// The tlog-cosignature spec's example signature input.
    #[test]
    fn cosignature_message_matches_spec() {
        let checkpoint = "example.com/behind-the-sofa\n20852163\n\
            CsUYapGGPo4dkMgIAUqom/Xajj7h2fB2MPA3j2jxq2I=\n";
        assert_eq!(
            Cosignature::message(checkpoint, 1679315147),
            format!("cosignature/v1\ntime 1679315147\n{checkpoint}"),
        );

        let cosignature = Cosignature {
            timestamp: 1679315147,
            signature: ed25519::Signature::new([7; 64]),
        };
        let bytes = cosignature.to_bytes();
        assert_eq!(bytes[..8], 1679315147u64.to_be_bytes());
        assert_eq!(Cosignature::from_bytes(&bytes), Some(cosignature));
        assert_eq!(Cosignature::from_bytes(&bytes[1..]), None);
    }

    /// Pins RFC 6962 hashing: the empty tree, and the trees of the first one
    /// and two leaves of the RFC 6962 test vectors (`""`, `"\0"`).
    #[test]
    fn merkle_hash_snapshot() {
        assert_eq!(
            empty_root().to_string(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        );
        let first = leaf_hash(b"");
        assert_eq!(
            first.to_string(),
            "6e340b9cffb37a989ca544e6bb780a2c78901d3fb33738768511a30617afa01d",
        );
        assert_eq!(
            node_hash(&first, &leaf_hash(b"\0")).to_string(),
            "fac54203e7cc696cf0dfcb42c92a1d9dbaf70ad9e621f4bd8d98662f00e3c125",
        );
    }

    fn release_entry() -> LogEntry {
        LogEntry {
            published_at: 1794027600,
            event: LogEvent::Release {
                version: semver::Version::new(0, 1, 0),
                image: ImageRelease {
                    image_id: Sha256Digest::new([1; 32]),
                    revision: "0".repeat(40),
                    release_date: "2026-11-07".to_owned(),
                    release_url: "https://example.invalid/v0.1.0".to_owned(),
                    debug: false,
                    azure_cvm: Some(AzureCvmMeasurements {
                        pcr4: Sha256Digest::new([4; 32]),
                        pcr9: Sha256Digest::new([9; 32]),
                        pcr11: Sha256Digest::new([11; 32]),
                    }),
                    tdx: None,
                },
            },
        }
    }

    /// Pins the entry format, which the release key signs and monitors read.
    #[test]
    fn entry_json_snapshot() {
        let json = serde_json::json!({
            "published_at": 1794027600,
            "event": {
                "release": {
                    "version": "0.1.0",
                    "image": {
                        "image_id": "01".repeat(32),
                        "revision": "0".repeat(40),
                        "release_date": "2026-11-07",
                        "release_url": "https://example.invalid/v0.1.0",
                        "debug": false,
                        "azure_cvm": {
                            "pcr4": "04".repeat(32),
                            "pcr9": "09".repeat(32),
                            "pcr11": "0b".repeat(32),
                        },
                    },
                },
            },
        });
        let entry = release_entry();
        assert_eq!(serde_json::to_value(&entry).unwrap(), json);
        assert_eq!(serde_json::from_value::<LogEntry>(json).unwrap(), entry);

        let revocation = LogEntry {
            published_at: 1794027601,
            event: LogEvent::Revocation {
                image_id: Sha256Digest::new([1; 32]),
                reason: "CVE-2026-0001".to_owned(),
            },
        };
        let json = serde_json::json!({
            "published_at": 1794027601,
            "event": {
                "revocation": {
                    "image_id": "01".repeat(32),
                    "reason": "CVE-2026-0001",
                },
            },
        });
        assert_eq!(serde_json::to_value(&revocation).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<LogEntry>(json).unwrap(),
            revocation
        );
    }

    /// Pins the proof format, which hostd will serve and clients read.
    #[test]
    fn release_proof_json_snapshot() {
        let entry = "{}\n\n— lexe.cloud/release AAAAAAE=\n";
        let checkpoint = "lexe.cloud/releases\n1\n\
            AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=\n\n\
            — lexe.cloud/releases AAAAAAI=\n";
        let proof = ReleaseProof {
            entry: SignedEntry(SignedNote::try_from(entry.to_owned()).unwrap()),
            proof: InclusionProof {
                leaf_index: 0,
                hashes: vec![Sha256Digest::new([2; 32])],
            },
            checkpoint: SignedNote::try_from(checkpoint.to_owned()).unwrap(),
        };
        let json = serde_json::json!({
            "entry": entry,
            "proof": {
                "leaf_index": 0,
                "hashes": ["02".repeat(32)],
            },
            "checkpoint": checkpoint,
        });
        assert_eq!(serde_json::to_value(&proof).unwrap(), json);
        assert_eq!(
            serde_json::from_value::<ReleaseProof>(json).unwrap(),
            proof
        );
    }

    /// Pins the policy format, which clients keep in their configuration.
    #[test]
    fn log_policy_json_snapshot() {
        let policy = LogPolicy {
            allow_debug: false,
            floor: Some(Floor {
                tree_size: 3,
                version: semver::Version::new(0, 1, 0),
            }),
            log_key: ed25519::PublicKey::new([1; 32]),
            log_name: "lexe.cloud/releases".to_owned(),
            release_key: ed25519::PublicKey::new([2; 32]),
            witness_keys: vec![WitnessKey {
                name: "witness.example/w1".to_owned(),
                key: ed25519::PublicKey::new([3; 32]),
            }],
            witness_threshold: 1,
        };
        let json = serde_json::json!({
            "allow_debug": false,
            "floor": { "tree_size": 3, "version": "0.1.0" },
            "log_key": "01".repeat(32),
            "log_name": "lexe.cloud/releases",
            "release_key": "02".repeat(32),
            "witness_keys": [{
                "name": "witness.example/w1",
                "key": "03".repeat(32),
            }],
            "witness_threshold": 1,
        });
        assert_eq!(serde_json::to_value(&policy).unwrap(), json);
        assert_eq!(serde_json::from_value::<LogPolicy>(json).unwrap(), policy);
    }
}
