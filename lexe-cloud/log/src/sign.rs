//! Signing the log's notes: entries with the release key, checkpoints with
//! the log key, and cosignatures with a witness key.

use lexe_byte_array::ByteArray;
use lexe_cloud_core::log::{
    Checkpoint, Cosignature, KeyId, LogEntry, NoteError, NoteSignature,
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
    let json = serde_json::to_string(entry).expect("Entries serialize");
    let text = format!("{json}\n");
    let signature = sign_note(&text, SignedEntry::KEY_NAME, release_key);
    // Compact JSON is one line without control characters.
    let note = SignedNote::new(&text, &[signature]).expect("Valid note");
    SignedEntry(note)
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
