//! Signing the logs' notes: entries with the key of their kind, checkpoints
//! with the log key, and cosignatures with a witness key.

use lexe_byte_array::ByteArray;
use lexe_cloud_core::log::{
    Checkpoint, Cosignature, Entry, KeyId, LogEntry, NoteError, NoteSignature,
    SignatureType, SignedEntry, SignedNote,
};
use lexe_crypto::ed25519;

/// `key`'s Ed25519 note signature on `text`, under the key name `name`.
pub fn sign_note<'a>(
    text: &str,
    name: &'a str,
    key: &ed25519::KeyPair,
) -> NoteSignature<'a> {
    NoteSignature {
        name,
        key_id: KeyId::new(name, SignatureType::Ed25519, key.public_key()),
        signature: key.sign_raw(text.as_bytes()).to_vec(),
    }
}

/// Signs `entry` with the release key.
pub fn sign_entry(
    entry: &LogEntry,
    release_key: &ed25519::KeyPair,
) -> SignedEntry {
    SignedEntry(sign_leaf(entry, release_key))
}

/// Signs `entry`, of any log, with `key`, under its kind's key name.
pub fn sign_leaf<E: Entry>(entry: &E, key: &ed25519::KeyPair) -> SignedNote {
    let json = serde_json::to_string(entry).expect("Entries serialize");
    let text = format!("{json}\n");
    let signature = sign_note(&text, E::KEY_NAME, key);
    // Compact JSON is one line without control characters.
    SignedNote::new(&text, &[signature]).expect("Valid note")
}

/// Signs `checkpoint` with the log key, named by the log's origin. Fails if
/// the origin is not a valid key name.
pub fn sign_checkpoint(
    checkpoint: &Checkpoint,
    log_key: &ed25519::KeyPair,
) -> Result<SignedNote, NoteError> {
    let text = checkpoint.to_text();
    let signature = sign_note(&text, &checkpoint.origin, log_key);
    SignedNote::new(&text, &[signature])
}

/// `key`'s cosignature on the checkpoint `text` at `timestamp`, as the
/// witness `name`.
pub fn cosign<'a>(
    text: &str,
    name: &'a str,
    key: &ed25519::KeyPair,
    timestamp: u64,
) -> NoteSignature<'a> {
    let message = Cosignature::message(text, timestamp);
    let cosignature = Cosignature {
        timestamp,
        signature: key.sign_raw(message.as_bytes()),
    };
    NoteSignature {
        name,
        key_id: KeyId::new(name, SignatureType::Cosignature, key.public_key()),
        signature: cosignature.to_bytes().to_vec(),
    }
}
