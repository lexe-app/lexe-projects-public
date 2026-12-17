//! Sealing under the log key, which only the user's devices and homes hold,
//! so the server keeps the log's records and blobs as ciphertext and learns
//! only their padded lengths.
//!
//! The data is padded in a frame (`frame`), and the frame is sealed as
//! [`lexe_crypto::aes`] does it: AES-256-GCM under a key derived for each
//! message from 32 random bytes, which lead the ciphertext. Records and
//! blobs have associated data of their own, so neither opens as the other.
//! A blob's data is its bytes; a record's is its writer's signature, then
//! its JSON ([`SignedRecord`]). A home's vault ([`vault`](crate::vault)) is
//! sealed the same way, under a key of its own.

use std::iter;

use lexe_byte_array::ByteArray;
use lexe_crypto::{aes::AesMasterKey, ed25519, rng::Crng};
use lexe_sha256::sha256;
use secrecy::{ExposeSecret, Secret};

use crate::{
    ids::BlobHash,
    log::{Record, SignedRecord},
};

/// Seals the log's records and its blobs. Serialized as a 64-character hex
/// string.
pub struct LogKey {
    bytes: Secret<[u8; 32]>,
    aes: AesMasterKey,
}

/// A blob, sealed and named.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SealedBlob {
    pub hash: BlobHash,
    pub data: Vec<u8>,
}

/// Too long to seal: the sealed record or blob would exceed its limit.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
#[error("Too long to seal: {len} bytes sealed, more than {max}")]
pub struct TooLong {
    pub len: usize,
    pub max: usize,
}

/// Why a sealed record, blob or vault didn't open. Never quotes the
/// plaintext.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum OpenError {
    /// Longer than its kind may take, so refused unread.
    #[error("Too long to open")]
    TooLong,
    /// The wrong key or kind, or tampered with or truncated.
    #[error("Does not open with its key")]
    Decrypt,
    /// A frame no writer makes: a key holder's bug, or a forgery by one.
    #[error("Malformed padding")]
    Padding,
    #[error("Malformed record")]
    Malformed,
    #[error("The blob's hash is not its name")]
    WrongHash,
}

/// The most a sealed record may take: 1 MiB.
pub const MAX_RECORD_LEN: usize = 1024 * 1024;
/// The most one append may take: 16 MiB of sealed records, and at most
/// [`AppendRequest::MAX_RECORDS`](crate::api::AppendRequest::MAX_RECORDS) of
/// them.
pub const MAX_APPEND_LEN: usize = 16 * 1024 * 1024;
/// The most JSON a record may hold, so that it seals, signed, within
/// [`MAX_RECORD_LEN`].
pub const MAX_RECORD_JSON_LEN: usize =
    frame::max_data_len(MAX_RECORD_LEN) - ed25519::Signature::LEN;
/// The most a sealed blob may take: 32 MiB.
pub const MAX_BLOB_LEN: usize = 32 * 1024 * 1024;
/// The most data a blob may hold, so that it seals within [`MAX_BLOB_LEN`]:
/// the largest file a message may carry, about 31.5 MiB.
pub const MAX_BLOB_DATA_LEN: usize = frame::max_data_len(MAX_BLOB_LEN);

impl LogKey {
    const RECORD_AAD: &[u8] = b"lexe.bot/record/v1";
    const BLOB_AAD: &[u8] = b"lexe.bot/blob/v1";

    pub(crate) fn new(bytes: Secret<[u8; 32]>) -> Self {
        let aes = AesMasterKey::new(bytes.expose_secret());
        Self { bytes, aes }
    }

    /// `record`, signed by `key`, its writer's ([`SignedRecord::sign`]),
    /// then framed and sealed, if it fits in [`MAX_RECORD_LEN`].
    pub fn seal_record<R: Crng>(
        &self,
        rng: &mut R,
        key: &ed25519::KeyPair,
        record: &Record,
    ) -> Result<Vec<u8>, TooLong> {
        let json = serde_json::to_vec(record).expect("Records serialize");
        self.seal_record_json(rng, key, &json)
    }

    /// `signed` framed and sealed as it is, if it fits in
    /// [`MAX_RECORD_LEN`]: a device's, which two keys sign
    /// ([`SignedRecord::sign_from_device`]).
    pub fn seal_signed<R: Crng>(
        &self,
        rng: &mut R,
        signed: &SignedRecord,
    ) -> Result<Vec<u8>, TooLong> {
        let data = signed.to_bytes();
        self.seal(rng, Self::RECORD_AAD, &data, MAX_RECORD_LEN)
    }

    /// Seals a record's `json` as [`Self::seal_record`] does, so that a test
    /// can write a record as a later version would.
    pub fn seal_record_json<R: Crng>(
        &self,
        rng: &mut R,
        key: &ed25519::KeyPair,
        json: &[u8],
    ) -> Result<Vec<u8>, TooLong> {
        let sig = SignedRecord::sign_json(key, json);
        let data = [sig.as_slice(), json].concat();
        self.seal(rng, Self::RECORD_AAD, &data, MAX_RECORD_LEN)
    }

    /// Opens a record as its writer signed it, its signature not yet
    /// checked ([`SignedRecord`]).
    pub fn open_record(
        &self,
        sealed: &[u8],
    ) -> Result<SignedRecord, OpenError> {
        let mut data = self.open(Self::RECORD_AAD, sealed, MAX_RECORD_LEN)?;
        let sig = data
            .first_chunk::<{ ed25519::Signature::LEN }>()
            .ok_or(OpenError::Malformed)?;
        let sig = ed25519::Signature::new(*sig);
        data.drain(..ed25519::Signature::LEN);
        SignedRecord::parse(sig, data).map_err(|_| OpenError::Malformed)
    }

    /// `data` framed, sealed and named by its hash, if it fits in
    /// [`MAX_BLOB_LEN`].
    pub fn seal_blob<R: Crng>(
        &self,
        rng: &mut R,
        data: &[u8],
    ) -> Result<SealedBlob, TooLong> {
        let data = self.seal(rng, Self::BLOB_AAD, data, MAX_BLOB_LEN)?;
        let hash = BlobHash::from_array(sha256::digest(&data).to_array());
        Ok(SealedBlob { hash, data })
    }

    /// Opens a blob, checking that `hash` names it.
    pub fn open_blob(
        &self,
        hash: &BlobHash,
        sealed: &[u8],
    ) -> Result<Vec<u8>, OpenError> {
        if sealed.len() > MAX_BLOB_LEN {
            return Err(OpenError::TooLong);
        }
        if sha256::digest(sealed).as_array() != hash.as_array() {
            return Err(OpenError::WrongHash);
        }
        self.open(Self::BLOB_AAD, sealed, MAX_BLOB_LEN)
    }

    fn seal<R: Crng>(
        &self,
        rng: &mut R,
        aad: &[u8],
        data: &[u8],
        max: usize,
    ) -> Result<Vec<u8>, TooLong> {
        seal(&self.aes, rng, &[aad], data, max)
    }

    fn open(
        &self,
        aad: &[u8],
        sealed: &[u8],
        max: usize,
    ) -> Result<Vec<u8>, OpenError> {
        open(&self.aes, &[aad], sealed, max)
    }
}

impl ExposeSecret<[u8; 32]> for LogKey {
    fn expose_secret(&self) -> &[u8; 32] {
        self.bytes.expose_secret()
    }
}

/// `data`, framed and sealed under `key` with `aad`, if it fits in `max`.
pub(crate) fn seal<R: Crng>(
    key: &AesMasterKey,
    rng: &mut R,
    aad: &[&[u8]],
    data: &[u8],
    max: usize,
) -> Result<Vec<u8>, TooLong> {
    let len = frame::sealed_len(data.len());
    if len > max {
        return Err(TooLong { len, max });
    }
    let frame_len = frame::len(data.len());
    let sealed =
        key.encrypt(rng, aad, Some(frame_len), &|out| frame::write(out, data));
    debug_assert_eq!(sealed.len(), len);
    Ok(sealed)
}

/// The data `sealed` holds under `key` with `aad`, unless it is longer than
/// `max`, which it refuses unread.
pub(crate) fn open(
    key: &AesMasterKey,
    aad: &[&[u8]],
    sealed: &[u8],
    max: usize,
) -> Result<Vec<u8>, OpenError> {
    if sealed.len() > max {
        return Err(OpenError::TooLong);
    }
    let plaintext = key
        .decrypt(aad, sealed.to_vec())
        .map_err(|_| OpenError::Decrypt)?;
    frame::read(plaintext)
}

/// The frame of a sealed plaintext: the data's length (4 bytes,
/// big-endian), the data, and zeros up to the frame's Padmé length.
mod frame {
    use super::*;

    const PREFIX_LEN: usize = 4;

    /// The frame's length for `data_len` bytes of data.
    pub(super) const fn len(data_len: usize) -> usize {
        padme(PREFIX_LEN + data_len)
    }

    /// The ciphertext's length for `data_len` bytes of data.
    pub(super) const fn sealed_len(data_len: usize) -> usize {
        lexe_crypto::aes::encrypted_len(len(data_len))
    }

    /// The most data that seals within `max` bytes.
    pub(super) const fn max_data_len(max: usize) -> usize {
        // Binary search, as the sealed length rises with the data's.
        let (mut lo, mut hi) = (0, max);
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if sealed_len(mid) <= max {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        lo
    }

    /// Appends `data`'s frame to `out`.
    pub(super) fn write(out: &mut Vec<u8>, data: &[u8]) {
        let data_len = u32::try_from(data.len()).expect("Sealing bounds it");
        let padding = len(data.len()) - PREFIX_LEN - data.len();
        out.extend_from_slice(&data_len.to_be_bytes());
        out.extend_from_slice(data);
        out.extend(iter::repeat_n(0, padding));
    }

    /// The data in `frame`, if `frame` is exactly what [`write()`] makes of
    /// it.
    pub(super) fn read(mut frame: Vec<u8>) -> Result<Vec<u8>, OpenError> {
        let (prefix, rest) = frame
            .split_first_chunk::<PREFIX_LEN>()
            .ok_or(OpenError::Padding)?;
        let data_len = usize::try_from(u32::from_be_bytes(*prefix))
            .map_err(|_| OpenError::Padding)?;
        let (_, padding) =
            rest.split_at_checked(data_len).ok_or(OpenError::Padding)?;
        let canonical = frame.len() == len(data_len)
            && padding.iter().all(|byte| *byte == 0);
        if !canonical {
            return Err(OpenError::Padding);
        }
        frame.truncate(PREFIX_LEN + data_len);
        frame.drain(..PREFIX_LEN);
        Ok(frame)
    }

    /// Padmé (Nikitin et al., "Reducing Metadata Leakage from Encrypted
    /// Files and Communication with PURBs", 2019): `len` rounded up to a
    /// multiple of `2^(e - floor(log2 e) - 1)`, where `e = floor(log2 len)`.
    /// That adds at most about 12%, less as lengths grow, and leaves each
    /// length revealing only `O(log log len)` bits.
    pub(super) const fn padme(len: usize) -> usize {
        if len < 2 {
            return len;
        }
        let e = len.ilog2();
        let s = e.ilog2() + 1;
        let mask = (1usize << (e - s)) - 1;
        (len + mask) & !mask
    }
}

#[cfg(test)]
mod test {
    use lexe_crypto::rng::FastRng;
    use lexe_hex::hex;
    use proptest::prelude::*;
    use secrecy::Secret;

    use super::*;
    use crate::{
        ids::{ChatId, HomeId, WriterId},
        keys::AgentSecret,
        log::{
            Body,
            model::{Model, NotApplied},
        },
    };

    fn log_key(byte: u8) -> LogKey {
        AgentSecret::new(Secret::new([byte; 32])).derive_log_key()
    }

    /// The key the records' writer signs with.
    fn writer_key() -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&[1; 32])
    }

    fn record(title_len: usize) -> Record {
        Record {
            v: Record::VERSION,
            epoch: 0,
            writer: WriterId::from_array([1; 16]),
            n: 0,
            at: 1_700_000_000_000,
            body: Body::Request {
                home: HomeId::from_array([3; 16]),
                chat: Some(ChatId::from_array([2; 16])),
                request: crate::log::Request::Rename {
                    title: "a".repeat(title_len),
                },
                run: None,
                trial: None,
            },
            device: None,
        }
    }

    /// Pins Padmé, which every reader of the log relies on to tell a
    /// writer's frame from a forgery. Recomputed independently from the
    /// paper's pseudocode in Python.
    #[test]
    fn padme_snapshot() {
        let cases = [
            (0, 0),
            (1, 1),
            (4, 4),
            (7, 7),
            (9, 10),
            (17, 18),
            (100, 104),
            (1000, 1024),
            (1025, 1088),
            (65537, 67584),
            (1_000_000, 1_015_808),
            (33_554_432, 33_554_432),
            (33_554_433, 34_603_008),
        ];
        for (len, padded) in cases {
            assert_eq!(frame::padme(len), padded, "{len}");
        }
    }

    proptest! {
        /// A key holder who changes any one bit of a sealed record's
        /// plaintext, frame and all, makes a record that doesn't open, or
        /// that the model drops: never one that it applies.
        #[test]
        fn a_changed_bit_never_applies(bit in any::<prop::sample::Index>()) {
            let key = log_key(1);
            let mut rng = FastRng::from_u64(1);
            let writer = writer_key();
            // A device's, which an empty model applies.
            let record = Record {
                body: Body::Delete {
                    chat: ChatId::from_array([2; 16]),
                },
                ..record(0)
            };
            let json = serde_json::to_vec(&record).unwrap();
            let sig = SignedRecord::sign_json(&writer, &json);
            let mut plaintext = Vec::new();
            frame::write(&mut plaintext, &[sig.as_slice(), &json].concat());
            let mut seal = |plaintext: &[u8]| {
                key.aes.encrypt(&mut rng, &[LogKey::RECORD_AAD], None, &|out| {
                    out.extend_from_slice(plaintext)
                })
            };
            // `None` for a record that doesn't open.
            let apply = |sealed: &[u8]| {
                let opened = key.open_record(sealed).ok()?;
                Some(Model::new(*writer.public_key(), 0).apply(1, opened))
            };

            prop_assert!(matches!(apply(&seal(&plaintext)), Some(Ok(_))));
            let bit = bit.index(plaintext.len() * 8);
            plaintext[bit / 8] ^= 1 << (bit % 8);
            let result = apply(&seal(&plaintext));
            prop_assert!(
                matches!(result, None | Some(Err(NotApplied::Dropped))),
                "{result:?}",
            );
        }

        #[test]
        fn padme_rounds_up_little(len in 0usize..=1 << 30) {
            let padded = frame::padme(len);
            prop_assert!(padded >= len);
            prop_assert_eq!(frame::padme(padded), padded);
            prop_assert!(padded - len <= len / 8 + 1);
        }

        #[test]
        fn frames_round_trip(
            data in prop::collection::vec(any::<u8>(), 0..2000),
        ) {
            let key = log_key(1);
            let mut rng = FastRng::from_u64(1);
            let aad = LogKey::BLOB_AAD;
            let sealed = key.seal(&mut rng, aad, &data, MAX_BLOB_LEN).unwrap();
            prop_assert_eq!(sealed.len(), frame::sealed_len(data.len()));
            let opened = key.open(aad, &sealed, MAX_BLOB_LEN).unwrap();
            prop_assert_eq!(opened, data);
        }
    }

    /// A record opens as its writer signed it, byte for byte.
    #[test]
    fn records_round_trip_at_their_padded_length() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let writer = writer_key();
        for title_len in [0, 1, 100, 10_000] {
            let record = record(title_len);
            let json = serde_json::to_vec(&record).unwrap();
            let sealed = key.seal_record(&mut rng, &writer, &record).unwrap();
            let data_len = 64 + json.len();
            assert_eq!(sealed.len(), 1 + 32 + frame::padme(4 + data_len) + 16);

            let opened = key.open_record(&sealed).unwrap();
            assert_eq!(opened, SignedRecord::sign(&writer, record));
            assert!(opened.is_signed_by(writer.public_key()));
            let stranger = ed25519::KeyPair::from_seed(&[2; 32]);
            assert!(!opened.is_signed_by(stranger.public_key()));
        }

        // A device's, which its own key signs too.
        let device = ed25519::KeyPair::from_seed(&[3; 32]);
        let signed =
            SignedRecord::sign_from_device(&writer, &device, record(1));
        let sealed = key.seal_signed(&mut rng, &signed).unwrap();
        let opened = key.open_record(&sealed).unwrap();
        assert_eq!(opened, signed);
        assert_eq!(opened.device(), Some(*device.public_key()));
    }

    #[test]
    fn sealing_refuses_what_is_too_long() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let writer = writer_key();
        let err = key
            .seal_record(&mut rng, &writer, &record(MAX_RECORD_LEN))
            .unwrap_err();
        assert_eq!(err.max, MAX_RECORD_LEN);
        assert!(err.len > MAX_RECORD_LEN);

        // A record of the most JSON a record holds seals within the limit,
        // and one more byte doesn't.
        assert_eq!(MAX_RECORD_JSON_LEN, 1_032_124);
        let json_len = |record| serde_json::to_vec(&record).unwrap().len();
        let title_len = MAX_RECORD_JSON_LEN - json_len(record(0));
        assert_eq!(json_len(record(title_len)), MAX_RECORD_JSON_LEN);
        let sealed = key
            .seal_record(&mut rng, &writer, &record(title_len))
            .unwrap();
        assert!(sealed.len() <= MAX_RECORD_LEN);
        key.seal_record(&mut rng, &writer, &record(title_len + 1))
            .unwrap_err();

        // Likewise for a blob of the most data a blob holds.
        assert_eq!(MAX_BLOB_DATA_LEN, 33_030_140);
        let data = vec![7; MAX_BLOB_DATA_LEN];
        let sealed = key.seal_blob(&mut rng, &data).unwrap();
        assert!(sealed.data.len() <= MAX_BLOB_LEN);
        assert_eq!(key.open_blob(&sealed.hash, &sealed.data).unwrap(), data);
        let over = vec![7; MAX_BLOB_DATA_LEN + 1];
        let err = key.seal_blob(&mut rng, &over).unwrap_err();
        assert_eq!(err.max, MAX_BLOB_LEN);
    }

    #[test]
    fn opening_refuses_the_wrong_key_kind_or_bytes() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let sealed = key
            .seal_record(&mut rng, &writer_key(), &record(10))
            .unwrap();

        assert_eq!(
            log_key(2).open_record(&sealed).unwrap_err(),
            OpenError::Decrypt,
        );
        for len in [0, 1, 32, 48, sealed.len() - 1] {
            let truncated = &sealed[..len];
            let err = key.open_record(truncated).unwrap_err();
            assert_eq!(err, OpenError::Decrypt, "{len}");
        }
        for i in [0, 1, 40, sealed.len() - 1] {
            let mut tampered = sealed.clone();
            tampered[i] ^= 1;
            let err = key.open_record(&tampered).unwrap_err();
            assert_eq!(err, OpenError::Decrypt, "{i}");
        }

        // A record doesn't open as a blob, nor a blob as a record.
        let hash = BlobHash::from_array(sha256::digest(&sealed).to_array());
        assert_eq!(
            key.open_blob(&hash, &sealed).unwrap_err(),
            OpenError::Decrypt,
        );
        let blob = key.seal_blob(&mut rng, b"{}").unwrap();
        assert_eq!(
            key.open_record(&blob.data).unwrap_err(),
            OpenError::Decrypt,
        );
    }

    /// Pins the blobs' sealing, framing and associated data: a blob sealed
    /// once outside this code must open forever. It was sealed from the
    /// agent secret with Python's `hmac` and `cryptography`, as
    /// `lexe_crypto::aes` does it.
    #[test]
    fn sealed_blob_snapshot() {
        let sealed = hex::decode(
            "0033333333333333333333333333333333333333333333333333333333333333\
            33e57738de4447ae170982483b0ea5cf65c3368d794eefd08a2f022990a7930b\
            732fc99694dc379859ba8e21d8f2b1672be413e3c19ee9b13b",
        )
        .unwrap();
        let hash = BlobHash::from_array(hex::decode_const(
            b"d6b79dca124743b774a7b360c2884e9a1a9d68ae02a7c0e723bc588b64d89c5d",
        ));
        let opened = log_key(0).open_blob(&hash, &sealed).unwrap();
        assert_eq!(opened, b"A blob sealed once, to open forever.");
    }

    #[test]
    fn blobs_open_only_under_their_hash() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let blob = key.seal_blob(&mut rng, b"cat pictures").unwrap();
        assert_eq!(blob.hash.as_array(), sha256::digest(&blob.data).as_array());
        assert_eq!(
            key.open_blob(&blob.hash, &blob.data).unwrap(),
            b"cat pictures",
        );
        let other = BlobHash::from_array([0; 32]);
        assert_eq!(
            key.open_blob(&other, &blob.data).unwrap_err(),
            OpenError::WrongHash,
        );
        let mut tampered = blob.data.clone();
        tampered[40] ^= 1;
        assert_eq!(
            key.open_blob(&blob.hash, &tampered).unwrap_err(),
            OpenError::WrongHash,
        );
    }

    /// What is longer than its kind may take is refused unread: a blob
    /// before its hash is checked. What is at the limit is read, and here
    /// doesn't decrypt.
    #[test]
    fn opening_refuses_what_is_too_long() {
        let key = log_key(1);
        let at_limit = vec![0; MAX_RECORD_LEN];
        let err = key.open_record(&at_limit).unwrap_err();
        assert_eq!(err, OpenError::Decrypt);
        let over = vec![0; MAX_RECORD_LEN + 1];
        assert_eq!(key.open_record(&over).unwrap_err(), OpenError::TooLong);

        let at_limit = vec![0; MAX_BLOB_LEN];
        let hash = BlobHash::from_array(sha256::digest(&at_limit).to_array());
        let err = key.open_blob(&hash, &at_limit).unwrap_err();
        assert_eq!(err, OpenError::Decrypt);
        let over = vec![0; MAX_BLOB_LEN + 1];
        let err = key.open_blob(&hash, &over).unwrap_err();
        assert_eq!(err, OpenError::TooLong);
    }

    /// Frames that a key holder could seal but no writer makes are refused:
    /// every reader must agree on what a record says.
    #[test]
    fn opening_refuses_malformed_frames() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let mut seal_frame = |frame: &[u8]| {
            key.aes
                .encrypt(&mut rng, &[LogKey::BLOB_AAD], None, &|out| {
                    out.extend_from_slice(frame)
                })
        };

        let good = [&[0, 0, 0, 5][..], b"abcde", &[0]].concat();
        assert_eq!(good.len(), frame::padme(4 + 5));
        assert_eq!(
            key.open(LogKey::BLOB_AAD, &seal_frame(&good), MAX_BLOB_LEN)
                .unwrap(),
            b"abcde"
        );

        let malformed = [
            // No length.
            vec![0, 0, 5],
            // Longer than the frame.
            [&[0, 0, 0, 9][..], b"abcde", &[0]].concat(),
            // Not the padded length: too short, too long.
            [&[0, 0, 0, 5][..], b"abcde"].concat(),
            [&[0, 0, 0, 5][..], b"abcde", &[0, 0]].concat(),
            // Not zeros after the data.
            [&[0, 0, 0, 4][..], b"abcde", &[0]].concat(),
        ];
        for frame in malformed {
            let sealed = seal_frame(&frame);
            let err = key
                .open(LogKey::BLOB_AAD, &sealed, MAX_BLOB_LEN)
                .unwrap_err();
            assert_eq!(err, OpenError::Padding, "{frame:?}");
        }

        // Frames that open, but not as a record: too short to hold a
        // signature, or no JSON after it.
        let mut seal_record_data = |data: &[u8]| {
            key.aes
                .encrypt(&mut rng, &[LogKey::RECORD_AAD], None, &|out| {
                    frame::write(out, data)
                })
        };
        let json = serde_json::to_vec(&record(1)).unwrap();
        let sig = [7; 64];
        for data in [&sig[..63], &sig, &[&sig[..], b"abcde"].concat()] {
            let sealed = seal_record_data(data);
            let err = key.open_record(&sealed).unwrap_err();
            assert_eq!(err, OpenError::Malformed, "{data:?}");
        }

        // A record opens whoever signed it, for the model to check.
        let sealed = seal_record_data(&[&sig[..], &json].concat());
        let opened = key.open_record(&sealed).unwrap();
        let signed = SignedRecord::parse(ed25519::Signature::new(sig), json);
        assert_eq!(opened, signed.unwrap());
        assert!(!opened.is_signed_by(writer_key().public_key()));
    }

    /// Pins the sealing scheme, the record's JSON and signature, and the log
    /// key's derivation with a record signed and sealed once, which must
    /// open forever. Signed, sealed and opened independently with Python's
    /// `cryptography` from the agent secret, as `lexe_crypto::aes` does it.
    #[test]
    fn sealed_record_snapshot() {
        let sealed = hex::decode(
            "00cacb3a16b98919f98997022fa860398bb8c04372d98dde25a88ac1b58995fd\
             773f675342c1b9d7fbcd38e445d0c68eccc6062ef683865d99273f0ac9c7f18f\
             c259be891c6f9f155c09c11c030f962935668e6b3a6997e286fb7eeb87dcf8f3\
             c9cfaa13fb6c32fa57b83993d3d1fd81055124091f624d2466bfddb144d3a0a5\
             a6192ea681165197d864db4d2b9604e7500df82917cd421f4f339cdd99c7e3ca\
             ec17fdbe594fe67112f853a8bb89e17c6ba2b2a8edf3619514e2484510371b2b\
             39a5bb2b1758e561fbcb811978008ac484a3ca0cb05cc2a958816277cfd935a5\
             8050d28c44213671f2309fec6a65fa382be3c402756e0c76f52eb1ae7356284a\
             f8bbabf5632a7bc5fdc96e3df1c922ef2c59c65417b02701675050cfdabb7581\
             36ce0ecf2746e69c96397b2f24727ceae33a2f8780c25b5abd0f8cd7845b8409\
             c98c73c49d58c56311b29bedef80597d515432a57b458ac4523ee08e806bc90d\
             95fd60b9b51bffb4ac384cb84d3bfdc45f",
        )
        .unwrap();
        let opened = log_key(0).open_record(&sealed).unwrap();
        let json = "{\"v\":1,\"epoch\":0,\
                    \"writer\":\"01010101010101010101010101010101\",\
                    \"n\":0,\"at\":1700000000000,\"body\":{\"kind\":\"request\",\
                    \"home\":\"03030303030303030303030303030303\",\
                    \"chat\":\"02020202020202020202020202020202\",\
                    \"request\":{\"kind\":\"rename\",\"title\":\"aaa\"},\
                    \"run\":null}}";
        let sig = "972bea18a073a3a9266d234ad54c27b2c2869406c74e10f46fba76a675cfa5bd\
                   4fad55b57381cf1666bfe0aef81631a787bb65622b87c2e41d29429427438e03";
        let signed = SignedRecord::parse(sig.parse().unwrap(), json.into());
        assert_eq!(opened, signed.unwrap());
        assert_eq!(serde_json::from_str::<Record>(json).unwrap(), record(3));
        assert_eq!(serde_json::to_string(&record(3)).unwrap(), json);
        assert!(opened.is_signed_by(writer_key().public_key()));
    }
}
