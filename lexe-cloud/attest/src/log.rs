//! Verifies that a release is in Lexe's release log, by the client rule of
//! `BUILD.md` section 6: a [`ReleaseProof`]'s entry is a release signed by the
//! release key, included in a checkpoint that the log key signed and enough
//! witnesses cosigned, not revoked, not debug unless the policy allows it, and
//! not older than the client's floor. Formats are in [`lexe_cloud_core::log`].

use std::collections::HashSet;

use lexe_cloud_core::{
    log::{
        Checkpoint, Cosignature, Floor, InclusionProof, KeyId, LogEntry,
        LogEvent, LogPolicy, Note, NoteError, NoteSignature, ReleaseProof,
        SignatureType, SignedEntry, SignedNote, leaf_hash, node_hash,
    },
    measure::Sha256Digest,
    release::ImageRelease,
};
use lexe_crypto::ed25519;

/// A release that passed every check of a [`LogPolicy`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoggedRelease {
    pub version: semver::Version,
    pub image: ImageRelease,
    /// The client's floor once it accepts this release, to keep for the
    /// next verification.
    pub floor: Floor,
}

/// The check a release proof failed.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum LogError {
    #[error("Checkpoint has no signature from the log key")]
    LogSignatureMissing,
    #[error("Checkpoint's log signature does not verify")]
    LogSignatureInvalid,
    #[error("Checkpoint is malformed: {0}")]
    CheckpointMalformed(NoteError),
    #[error("Checkpoint is for another log, {0}")]
    WrongLog(String),
    #[error("Cosignature from witness {0} does not verify")]
    CosignatureInvalid(String),
    #[error(
        "Checkpoint has {found} witness cosignatures; the policy needs {needed}"
    )]
    TooFewCosignatures { found: usize, needed: usize },
    #[error("Checkpoint is smaller than tree size {0}, already accepted")]
    CheckpointRollback(u64),

    #[error("Entry is not in the checkpoint's tree")]
    NotIncluded,
    #[error("Entry has no signature from the release key")]
    ReleaseSignatureMissing,
    #[error("Entry's release signature does not verify")]
    ReleaseSignatureInvalid,
    #[error("Entry is malformed: {0}")]
    EntryMalformed(String),
    #[error("Entry is not a release")]
    NotARelease,
    #[error("Entry is not a revocation")]
    NotARevocation,

    #[error("Debug image")]
    Debug,
    #[error("Release {found} is older than release {floor}, already accepted")]
    ReleaseRollback {
        found: semver::Version,
        floor: semver::Version,
    },
    #[error("Image is revoked: {0}")]
    Revoked(String),
    #[error("Invalid revocation: {0}")]
    RevocationInvalid(Box<LogError>),
}

/// Verifies `proof` against `policy`, and that no proven revocation in
/// `revocations` names its image.
pub fn verify_release(
    proof: &ReleaseProof,
    policy: &LogPolicy,
    revocations: &[ReleaseProof],
) -> Result<LoggedRelease, LogError> {
    let (entry, tree_size) = verify_logged(proof, policy)?;
    let LogEvent::Release { version, image } = entry.event else {
        return Err(LogError::NotARelease);
    };

    if image.debug && !policy.allow_debug {
        return Err(LogError::Debug);
    }
    if let Some(floor) = &policy.floor {
        if tree_size < floor.tree_size {
            return Err(LogError::CheckpointRollback(floor.tree_size));
        }
        if version < floor.version {
            return Err(LogError::ReleaseRollback {
                found: version,
                floor: floor.version.clone(),
            });
        }
    }

    // A revocation counts only once it is logged, like a release.
    for revocation in revocations {
        let invalid = |e| LogError::RevocationInvalid(Box::new(e));
        let (entry, _) = verify_logged(revocation, policy).map_err(invalid)?;
        let LogEvent::Revocation { image_id, reason } = entry.event else {
            return Err(invalid(LogError::NotARevocation));
        };
        if image_id == image.image_id {
            return Err(LogError::Revoked(reason));
        }
    }

    let floor = Floor {
        tree_size,
        version: version.clone(),
    };
    Ok(LoggedRelease {
        version,
        image,
        floor,
    })
}

/// Verifies a checkpoint note: the log key signed it, and at least the
/// policy's threshold of distinct witness keys cosigned it.
pub fn verify_checkpoint(
    note: &SignedNote,
    policy: &LogPolicy,
) -> Result<Checkpoint, LogError> {
    let note = note.parse();
    let Note { text, signatures } = &note;

    // The log signs the text with its key, named by the log's origin.
    let LogPolicy {
        log_key, log_name, ..
    } = policy;
    let signed = verify_note_signature(&note, log_name, log_key)
        .ok_or(LogError::LogSignatureMissing)?;
    if !signed {
        return Err(LogError::LogSignatureInvalid);
    }
    let checkpoint =
        Checkpoint::parse(text).map_err(LogError::CheckpointMalformed)?;
    if checkpoint.origin != *log_name {
        return Err(LogError::WrongLog(checkpoint.origin));
    }

    // Each witness key counts once, whatever names it is listed under: an
    // Ed25519 cosignature does not commit to the witness's name.
    let mut cosigners = HashSet::new();
    for witness in &policy.witness_keys {
        let key_id =
            KeyId::new(&witness.name, SignatureType::Cosignature, &witness.key);
        let Some(bytes) = find_signature(signatures, &witness.name, key_id)
        else {
            continue;
        };
        let valid = Cosignature::from_bytes(bytes).is_some_and(|cosig| {
            let message = Cosignature::message(text, cosig.timestamp);
            let (key, signature) = (&witness.key, &cosig.signature);
            ed25519::verify::signed_bytes_by_signer(
                key,
                message.as_bytes(),
                signature,
            )
            .is_ok()
        });
        if !valid {
            return Err(LogError::CosignatureInvalid(witness.name.clone()));
        }
        cosigners.insert(witness.key);
    }
    if cosigners.len() < policy.witness_threshold {
        return Err(LogError::TooFewCosignatures {
            found: cosigners.len(),
            needed: policy.witness_threshold,
        });
    }

    Ok(checkpoint)
}

/// Whether `key` signed `note` under the key name `name`, with an Ed25519
/// note signature; `None` if no signature line is from that key.
pub fn verify_note_signature(
    note: &Note<'_>,
    name: &str,
    key: &ed25519::PublicKey,
) -> Option<bool> {
    let key_id = KeyId::new(name, SignatureType::Ed25519, key);
    let signature = find_signature(&note.signatures, name, key_id)?;
    let valid = ed25519::Signature::try_from(signature).is_ok_and(|sig| {
        let text = note.text.as_bytes();
        ed25519::verify::signed_bytes_by_signer(key, text, &sig).is_ok()
    });
    Some(valid)
}

/// Verifies that `leaf` is at `proof.leaf_index` in the tree `checkpoint`
/// heads (RFC 9162, section 2.1.3.2).
pub fn verify_inclusion(
    leaf: &[u8],
    proof: &InclusionProof,
    checkpoint: &Checkpoint,
) -> Result<(), LogError> {
    let root = inclusion_root(
        leaf_hash(leaf),
        proof.leaf_index,
        checkpoint.tree_size,
        &proof.hashes,
    );
    if root != Some(checkpoint.root_hash) {
        return Err(LogError::NotIncluded);
    }
    Ok(())
}

/// Verifies that `proof`'s entry is signed by the release key and in a
/// checkpoint the policy trusts. Returns the entry and the tree size.
fn verify_logged(
    proof: &ReleaseProof,
    policy: &LogPolicy,
) -> Result<(LogEntry, u64), LogError> {
    let checkpoint = verify_checkpoint(&proof.checkpoint, policy)?;
    let leaf = proof.entry.0.as_str().as_bytes();
    verify_inclusion(leaf, &proof.proof, &checkpoint)?;
    let entry = verify_entry(&proof.entry, &policy.release_key)?;
    Ok((entry, checkpoint.tree_size))
}

/// Verifies the release key's signature on an entry, and parses it.
fn verify_entry(
    entry: &SignedEntry,
    release_key: &ed25519::PublicKey,
) -> Result<LogEntry, LogError> {
    let note = entry.0.parse();
    let signed =
        verify_note_signature(&note, SignedEntry::KEY_NAME, release_key)
            .ok_or(LogError::ReleaseSignatureMissing)?;
    if !signed {
        return Err(LogError::ReleaseSignatureInvalid);
    }
    serde_json::from_str(note.text)
        .map_err(|e| LogError::EntryMalformed(e.to_string()))
}

/// The root an audit path leads to, or `None` if it can't be a path for
/// this index and tree size. RFC 9162's algorithm, with its names.
fn inclusion_root(
    leaf: Sha256Digest,
    leaf_index: u64,
    tree_size: u64,
    path: &[Sha256Digest],
) -> Option<Sha256Digest> {
    if leaf_index >= tree_size {
        return None;
    }
    // `fn_`: the node's index on its level; `sn`: the last node's index.
    let (mut fn_, mut sn) = (leaf_index, tree_size - 1);
    let mut r = leaf;
    for p in path {
        if sn == 0 {
            return None;
        }
        if fn_ & 1 == 1 || fn_ == sn {
            r = node_hash(p, &r);
            // Up through the levels where the node has no right sibling.
            while fn_ & 1 == 0 && fn_ != 0 {
                fn_ >>= 1;
                sn >>= 1;
            }
        } else {
            r = node_hash(&r, p);
        }
        fn_ >>= 1;
        sn >>= 1;
    }
    (sn == 0).then_some(r)
}

/// The signature from the key named `name` with ID `key_id`, if any.
fn find_signature<'a>(
    signatures: &'a [NoteSignature<'_>],
    name: &str,
    key_id: KeyId,
) -> Option<&'a [u8]> {
    signatures
        .iter()
        .find(|s| s.name == name && s.key_id == key_id)
        .map(|s| s.signature.as_slice())
}

#[cfg(test)]
mod test {
    use base64::{Engine, prelude::BASE64_STANDARD};
    use lexe_byte_array::ByteArray;

    use super::*;

    /// The first eight leaves of the RFC 6962 test vectors.
    const LEAVES: [&[u8]; 8] = [
        b"",
        b"\x00",
        b"\x10",
        b"\x20\x21",
        b"\x30\x31",
        b"\x40\x41\x42\x43",
        b"\x50\x51\x52\x53\x54\x55\x56\x57",
        b"\x60\x61\x62\x63\x64\x65\x66\x67\x68\x69\x6a\x6b\x6c\x6d\x6e\x6f",
    ];

    fn digest(hex: &str) -> Sha256Digest {
        Sha256Digest::from_hex(hex).unwrap()
    }

    /// Audit paths from the RFC 6962 test vectors, recomputed with Python's
    /// `hashlib` by the RFC's recursive definition.
    #[test]
    fn rfc6962_inclusion_vectors() {
        let root7 =
            "ddb89be403809e325750d3d263cd78929c2942b7942a34b77e122c9594a74c8c";
        let root8 =
            "5dc9da79a70659a9ad559cb701ded9a2ab9d823aad2f4960cfe370eff4604328";
        let cases: [(usize, u64, &str, &[&str]); 3] = [
            (
                0,
                8,
                root8,
                &[
                    "96a296d224f285c67bee93c30f8a309157f0daa35dc5b87e410b78630a09cfc7",
                    "5f083f0a1a33ca076a95279832580db3e0ef4584bdff1f54c8a360f50de3031e",
                    "6b47aaf29ee3c2af9af889bc1fb9254dabd31177f16232dd6aab035ca39bf6e4",
                ],
            ),
            (
                5,
                8,
                root8,
                &[
                    "bc1a0643b12e4d2d7c77918f44e0f4f79a838b6cf9ec5b5c283e1f4d88599e6b",
                    "ca854ea128ed050b41b35ffc1b87b8eb2bde461e9e3b5596ece6b9d5975a0ae0",
                    "d37ee418976dd95753c1c73862b9398fa2a2cf9b4ff0fdfe8b30cd95209614b7",
                ],
            ),
            (
                6,
                7,
                root7,
                &[
                    "0ebc5d3437fbe2db158b9f126a1d118e308181031d0a949f8dededebc558ef6a",
                    "d37ee418976dd95753c1c73862b9398fa2a2cf9b4ff0fdfe8b30cd95209614b7",
                ],
            ),
        ];
        for (index, tree_size, root, path) in cases {
            let checkpoint = Checkpoint {
                origin: "example.com/log".to_owned(),
                tree_size,
                root_hash: digest(root),
            };
            let mut proof = InclusionProof {
                leaf_index: index as u64,
                hashes: path.iter().map(|hex| digest(hex)).collect(),
            };
            let leaf = LEAVES[index];
            assert_eq!(verify_inclusion(leaf, &proof, &checkpoint), Ok(()));

            // Another leaf, index, or path, or a bigger tree, fails.
            let other = LEAVES[(index + 1) % 8];
            let fails = |leaf, proof: &InclusionProof, checkpoint| {
                verify_inclusion(leaf, proof, checkpoint)
                    == Err(LogError::NotIncluded)
            };
            assert!(fails(other, &proof, &checkpoint));
            let bigger = Checkpoint {
                tree_size: tree_size + 1,
                ..checkpoint.clone()
            };
            assert!(fails(leaf, &proof, &bigger));
            proof.leaf_index ^= 1;
            assert!(fails(leaf, &proof, &checkpoint));
            proof.leaf_index ^= 1;
            proof.hashes.pop();
            assert!(fails(leaf, &proof, &checkpoint));
        }

        // A single leaf is its own root.
        let checkpoint = Checkpoint {
            origin: "example.com/log".to_owned(),
            tree_size: 1,
            root_hash: leaf_hash(LEAVES[0]),
        };
        let proof = InclusionProof {
            leaf_index: 0,
            hashes: Vec::new(),
        };
        assert_eq!(verify_inclusion(LEAVES[0], &proof, &checkpoint), Ok(()));
        let past_the_end = InclusionProof {
            leaf_index: 1,
            ..proof
        };
        assert!(
            verify_inclusion(LEAVES[0], &past_the_end, &checkpoint).is_err()
        );
    }

    /// The signed-note spec's example verifies with its vkey
    /// `example.com/foo+530d903a+AekyeRrm56hApGFkyQR4ZCbV54Id2LKaANYcrnKv3U2k`.
    #[test]
    fn spec_note_signature_verifies() {
        let note = "This is an example message.\n\n— example.com/foo \
            Uw2QOkn8srV1yJGh2VYRlL1Tnagv1YEq6TfXppzi2ONncAlTgK7Ztg1ERYNZXsY\
            jOBH3mFXmRKuwHjG1Yu72IneyaQM=\n";
        let note = SignedNote::try_from(note.to_owned()).unwrap();
        let vkey = BASE64_STANDARD
            .decode("AekyeRrm56hApGFkyQR4ZCbV54Id2LKaANYcrnKv3U2k")
            .unwrap();
        let key = ed25519::PublicKey::try_from(&vkey[1..]).unwrap();

        let name = "example.com/foo";
        let parsed = note.parse();
        assert_eq!(verify_note_signature(&parsed, name, &key), Some(true));

        // Another text, a truncated signature, another key or name.
        let other_text = Note {
            text: "This is another message.\n",
            ..parsed.clone()
        };
        assert_eq!(verify_note_signature(&other_text, name, &key), Some(false));
        let mut truncated = parsed.clone();
        truncated.signatures[0].signature.pop();
        assert_eq!(verify_note_signature(&truncated, name, &key), Some(false));
        let other_key = ed25519::KeyPair::for_test(1);
        let other_key = other_key.public_key();
        assert_eq!(verify_note_signature(&parsed, name, other_key), None);
        assert_eq!(
            verify_note_signature(&parsed, "example.com/bar", &key),
            None
        );
    }

    #[test]
    fn entry_signature_and_json_are_checked() {
        let release_key = ed25519::KeyPair::for_test(1);
        let sign = |text: &str, key: &ed25519::KeyPair| {
            let name = SignedEntry::KEY_NAME;
            let key_id =
                KeyId::new(name, SignatureType::Ed25519, key.public_key());
            let signature = NoteSignature {
                name,
                key_id,
                signature: key.sign_raw(text.as_bytes()).to_vec(),
            };
            SignedEntry(SignedNote::new(text, &[signature]).unwrap())
        };
        let pk = release_key.public_key();

        let json = r#"{"published_at":1,"event":{"revocation":{"image_id":"0101010101010101010101010101010101010101010101010101010101010101","reason":"test"}}}"#;
        let text = format!("{json}\n");
        let entry = verify_entry(&sign(&text, &release_key), pk).unwrap();
        assert_eq!(entry.published_at, 1);

        let other = ed25519::KeyPair::for_test(2);
        assert_eq!(
            verify_entry(&sign(&text, &other), pk),
            Err(LogError::ReleaseSignatureMissing),
        );
        assert!(matches!(
            verify_entry(&sign("{}\n", &release_key), pk),
            Err(LogError::EntryMalformed(_)),
        ));
    }
}
