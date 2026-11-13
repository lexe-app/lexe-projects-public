//! Sealing under the log key, which only the user's devices and homes hold,
//! so the server keeps the log's records and blobs as ciphertext and learns
//! only their padded lengths.
//!
//! The plaintext is padded in a frame (`frame`), and the frame is sealed as
//! [`lexe_crypto::aes`] does it: AES-256-GCM under a key derived for each
//! message from 32 random bytes, which lead the ciphertext. Records and
//! blobs have associated data of their own, so neither opens as the other.

use std::iter;

use lexe_byte_array::ByteArray;
use lexe_crypto::{aes::AesMasterKey, rng::Crng};
use lexe_sha256::sha256;

use crate::{ids::BlobHash, log::Record};

/// Seals the log's records and its blobs.
pub struct LogKey(AesMasterKey);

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

/// Why a sealed record or blob didn't open. Never quotes the plaintext.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum OpenError {
    /// The wrong key or kind, or tampered with or truncated.
    #[error("Does not open with the log key")]
    Decrypt,
    /// A frame no writer makes: a key holder's bug, or a forgery by one.
    #[error("Malformed padding")]
    Padding,
    #[error("Malformed record")]
    Malformed,
    #[error("The blob's hash is not its name")]
    WrongHash,
}

/// The most a sealed record may take: 256 KiB.
pub const MAX_RECORD_LEN: usize = 256 * 1024;
/// The most a sealed blob may take: 32 MiB.
pub const MAX_BLOB_LEN: usize = 32 * 1024 * 1024;

impl LogKey {
    const RECORD_AAD: &[u8] = b"lexe.bot/record/v1";
    const BLOB_AAD: &[u8] = b"lexe.bot/blob/v1";

    pub(crate) fn new(key: &[u8; 32]) -> Self {
        Self(AesMasterKey::new(key))
    }

    /// `record` as JSON, framed and sealed, if it fits in
    /// [`MAX_RECORD_LEN`].
    pub fn seal_record<R: Crng>(
        &self,
        rng: &mut R,
        record: &Record,
    ) -> Result<Vec<u8>, TooLong> {
        let json = serde_json::to_vec(record).expect("Records serialize");
        self.seal(rng, Self::RECORD_AAD, &json, MAX_RECORD_LEN)
    }

    pub fn open_record(&self, sealed: &[u8]) -> Result<Record, OpenError> {
        let json = self.open(Self::RECORD_AAD, sealed)?;
        serde_json::from_slice(&json).map_err(|_| OpenError::Malformed)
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
        if sha256::digest(sealed).as_array() != hash.as_array() {
            return Err(OpenError::WrongHash);
        }
        self.open(Self::BLOB_AAD, sealed)
    }

    fn seal<R: Crng>(
        &self,
        rng: &mut R,
        aad: &[u8],
        data: &[u8],
        max: usize,
    ) -> Result<Vec<u8>, TooLong> {
        let len = frame::sealed_len(data.len());
        if len > max {
            return Err(TooLong { len, max });
        }
        let frame_len = frame::len(data.len());
        let sealed = self.0.encrypt(rng, &[aad], Some(frame_len), &|out| {
            frame::write(out, data)
        });
        debug_assert_eq!(sealed.len(), len);
        Ok(sealed)
    }

    fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, OpenError> {
        let plaintext = self
            .0
            .decrypt(&[aad], sealed.to_vec())
            .map_err(|_| OpenError::Decrypt)?;
        frame::read(plaintext)
    }
}

/// The frame of a sealed plaintext: the data's length (4 bytes,
/// big-endian), the data, and zeros up to the frame's Padmé length.
mod frame {
    use super::*;

    const PREFIX_LEN: usize = 4;

    /// The frame's length for `data_len` bytes of data.
    pub(super) fn len(data_len: usize) -> usize {
        padme(PREFIX_LEN + data_len)
    }

    /// The ciphertext's length for `data_len` bytes of data.
    pub(super) fn sealed_len(data_len: usize) -> usize {
        lexe_crypto::aes::encrypted_len(len(data_len))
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
    pub(super) fn padme(len: usize) -> usize {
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
        ids::{ChatId, WriterId},
        keys::AgentSecret,
        log::Body,
    };

    fn log_key(byte: u8) -> LogKey {
        AgentSecret::new(Secret::new([byte; 32])).derive_log_key()
    }

    fn record(title_len: usize) -> Record {
        Record {
            v: Record::VERSION,
            writer: WriterId::from_array([1; 16]),
            n: 0,
            at: 1_700_000_000_000,
            body: Body::Request {
                request: crate::log::Request::Rename {
                    chat: ChatId::from_array([2; 16]),
                    title: "a".repeat(title_len),
                },
            },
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
            prop_assert_eq!(key.open(aad, &sealed).unwrap(), data);
        }
    }

    #[test]
    fn records_round_trip_at_their_padded_length() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        for title_len in [0, 1, 100, 10_000] {
            let record = record(title_len);
            let json_len = serde_json::to_vec(&record).unwrap().len();
            let sealed = key.seal_record(&mut rng, &record).unwrap();
            assert_eq!(sealed.len(), 1 + 32 + frame::padme(4 + json_len) + 16);
            assert_eq!(key.open_record(&sealed).unwrap(), record);
        }
    }

    #[test]
    fn sealing_refuses_what_is_too_long() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let err = key.seal_record(&mut rng, &record(300_000)).unwrap_err();
        assert_eq!(err.max, MAX_RECORD_LEN);
        assert!(err.len > MAX_RECORD_LEN);

        // The longest title that fits, by binary search, and one more byte.
        let fits = |len| {
            let json = serde_json::to_vec(&record(len)).unwrap();
            frame::sealed_len(json.len()) <= MAX_RECORD_LEN
        };
        let (mut lo, mut hi) = (0, MAX_RECORD_LEN);
        while lo + 1 < hi {
            let mid = (lo + hi) / 2;
            if fits(mid) { lo = mid } else { hi = mid }
        }
        key.seal_record(&mut rng, &record(lo)).unwrap();
        key.seal_record(&mut rng, &record(lo + 1)).unwrap_err();
    }

    #[test]
    fn opening_refuses_the_wrong_key_kind_or_bytes() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let sealed = key.seal_record(&mut rng, &record(10)).unwrap();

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

    /// Frames that a key holder could seal but no writer makes are refused:
    /// every reader must agree on what a record says.
    #[test]
    fn opening_refuses_malformed_frames() {
        let key = log_key(1);
        let mut rng = FastRng::from_u64(1);
        let mut seal_frame = |frame: &[u8]| {
            key.0.encrypt(&mut rng, &[LogKey::BLOB_AAD], None, &|out| {
                out.extend_from_slice(frame)
            })
        };

        let good = [&[0, 0, 0, 5][..], b"abcde", &[0]].concat();
        assert_eq!(good.len(), frame::padme(4 + 5));
        assert_eq!(
            key.open(LogKey::BLOB_AAD, &seal_frame(&good)).unwrap(),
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
            let err = key.open(LogKey::BLOB_AAD, &sealed).unwrap_err();
            assert_eq!(err, OpenError::Padding, "{frame:?}");
        }

        // A frame that opens, but not as a record.
        let not_json = [&[0, 0, 0, 5][..], b"abcde", &[0]].concat();
        let sealed =
            key.0
                .encrypt(&mut rng, &[LogKey::RECORD_AAD], None, &|out| {
                    out.extend_from_slice(&not_json)
                });
        assert_eq!(key.open_record(&sealed).unwrap_err(), OpenError::Malformed);
    }

    /// Pins the sealing scheme and the log key's derivation with a record
    /// sealed once, which must open forever. Opened independently with Python's
    /// `cryptography` from the agent secret, as `lexe_crypto::aes` does it.
    #[test]
    fn sealed_record_snapshot() {
        let sealed = hex::decode(
            "00ee0c9a7ddc8bb06f8e60cef0f02fffd698ec1a2ef3e4007322d0f4561305b2\
             e2066c64d62c152dc626b15aa421cfd9cb3e48b3c181259ada7655b05116f94d\
             36ebeb31a077d892cf2722973237998ddc0e135f03e2831136d7b3fee9061f64\
             ee1f6be248ff9a5916a57e37dafe33df74f5ed1a444ff54c15b73ef1e61a783e\
             c7003db18ca1aaf5a332134376850c76600d6d8c416d1fcc7ec42f67683820ce\
             1d3093b5842fc4536978181fd26c5d636746a89b1ead207c0f052788d184283a\
             1652b579fc57b038f70266caff2d40175986ba8286035f9e81716079ede8d508\
             7908bdffc6ffd5e84fd206462fb0ee430e",
        )
        .unwrap();
        assert_eq!(log_key(0).open_record(&sealed).unwrap(), record(3));
    }
}
