//! Feedback: what a person writes Lexe about lexe.bot, with screenshots
//! and, if they choose, one chat in full. Their device builds it into one
//! bundle and seals it to Lexe's feedback key for its environment, so that
//! the backend keeps bytes it can't read and only the key's holder opens
//! them.
//!
//! Sealing is [`lexe_crypto::hpke`]'s, with [`INFO`] and no associated
//! data. The plaintext is the header's length (4 bytes, big-endian), the
//! header's JSON, then the pictures' bytes in the header's order. A reader
//! ignores fields it doesn't know, so a later version may add some.

use std::borrow::Cow;

use lexe_crypto::{hpke, rng::Crng};
use lexe_hex::hex;
use serde::{Deserialize, Serialize};

use crate::{
    ids::{ChatId, ModelId},
    seal::{MAX_BLOB_LEN, TooLong},
    version::Software,
};

/// Dev's feedback key.
pub const DEV_KEY: [u8; 32] = hex::decode_const(
    b"b35ffd4ba24ba1131b62b945364f47e381fcdc0d991a6235263a0798e26b7579",
);
/// Staging's feedback key.
pub const STAGING_KEY: [u8; 32] = hex::decode_const(
    b"c4d5c01196dd7d6454f3f09ac302b75f1cacb2088bffc3835342f022dd14c270",
);
/// Prod's feedback key. A deployment without one sends no feedback, and its
/// backend keeps none.
pub const PROD_KEY: Option<[u8; 32]> = Some(hex::decode_const(
    b"7bba53b679309e3e1e5955f17a1cfee25cfee7ee6b38b020be5f417f5c53a773",
));

/// The HPKE `info` of a feedback, which no other sealing uses.
pub const INFO: &[u8] = b"lexe.bot/feedback/v1";

/// The most a sealed feedback may take: a blob's most, 32 MiB.
pub const MAX_SEALED_LEN: usize = MAX_BLOB_LEN;

/// The plaintext's layout.
const VERSION: u32 = 1;

/// The length of the header's length.
const PREFIX_LEN: usize = 4;

/// A feedback, as its sender's device builds it and Lexe opens it. Its
/// account is the request's, so it isn't here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Feedback {
    /// At most [`Self::MAX_CHARS`] characters, or none if a picture says
    /// it.
    pub text: String,
    /// The client that sent it.
    pub software: Software,
    /// The chat they chose to include.
    pub chat: Option<FeedbackChat>,
    /// At most [`Self::MAX_PICTURES`].
    pub pictures: Vec<FeedbackPicture>,
}

/// A chat included in a feedback, whole.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FeedbackChat {
    pub id: ChatId,
    pub title: String,
    pub model: Option<ModelId>,
    /// Its export at the fullest detail, as Markdown.
    pub export: String,
}

/// A picture of a feedback, such as a screenshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FeedbackPicture {
    /// Its file's name on the sender's device, which may be anything.
    pub name: String,
    /// e.g. `image/png`.
    pub media_type: String,
    pub data: Vec<u8>,
}

/// Why a feedback didn't seal.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum SealError {
    #[error(transparent)]
    TooLong(#[from] TooLong),
    /// The key is a low-order point, which no key pair has.
    #[error("Not a feedback key")]
    Key,
}

/// Why a sealed feedback didn't open.
#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum OpenError {
    /// Over [`MAX_SEALED_LEN`], so refused unread.
    #[error("Too long to open")]
    TooLong,
    /// Sealed to another key, or tampered with.
    #[error("Does not open with this key")]
    Decrypt,
    /// Of a later client's layout.
    #[error("Of layout {0}, newer than this version reads")]
    Newer(u32),
    /// A plaintext no client makes.
    #[error("Malformed")]
    Malformed,
}

/// The plaintext's header: all but the pictures' bytes.
#[derive(Serialize, Deserialize)]
struct Header<'a> {
    v: u32,
    text: Cow<'a, str>,
    software: Cow<'a, Software>,
    chat: Option<Cow<'a, FeedbackChat>>,
    pictures: Vec<PictureHeader<'a>>,
}

/// A picture in the header, whose `len` bytes follow it.
#[derive(Serialize, Deserialize)]
struct PictureHeader<'a> {
    name: Cow<'a, str>,
    media_type: Cow<'a, str>,
    len: u64,
}

/// A header's version alone, of whatever layout.
#[derive(Deserialize)]
struct Version {
    v: u32,
}

impl Feedback {
    pub const MAX_CHARS: usize = 10_000;
    pub const MAX_PICTURES: usize = 20;

    /// Seals it to `key`, if it fits in [`MAX_SEALED_LEN`].
    pub fn seal(
        &self,
        rng: &mut impl Crng,
        key: &hpke::PublicKey,
    ) -> Result<Vec<u8>, SealError> {
        let pictures = self
            .pictures
            .iter()
            .map(|picture| PictureHeader {
                name: Cow::Borrowed(&picture.name),
                media_type: Cow::Borrowed(&picture.media_type),
                len: picture.data.len() as u64,
            })
            .collect();
        let header = Header {
            v: VERSION,
            text: Cow::Borrowed(&self.text),
            software: Cow::Borrowed(&self.software),
            chat: self.chat.as_ref().map(Cow::Borrowed),
            pictures,
        };
        let header = serde_json::to_vec(&header).expect("Headers serialize");

        let data_len =
            self.pictures.iter().map(|p| p.data.len()).sum::<usize>();
        let plaintext_len = PREFIX_LEN + header.len() + data_len;
        let len = plaintext_len + hpke::SEAL_OVERHEAD;
        if len > MAX_SEALED_LEN {
            let max = MAX_SEALED_LEN;
            return Err(TooLong { len, max }.into());
        }

        let mut plaintext = Vec::with_capacity(plaintext_len);
        let header_len = u32::try_from(header.len()).expect("Under the max");
        plaintext.extend_from_slice(&header_len.to_be_bytes());
        plaintext.extend_from_slice(&header);
        for picture in &self.pictures {
            plaintext.extend_from_slice(&picture.data);
        }
        key.seal(rng, INFO, &[], &plaintext)
            .map_err(|_| SealError::Key)
    }

    /// Opens `sealed` with `key`. The header must fit in the plaintext, and
    /// the pictures' lengths must add up to the bytes after it, before any
    /// picture is copied out.
    pub fn open(key: &hpke::KeyPair, sealed: &[u8]) -> Result<Self, OpenError> {
        if sealed.len() > MAX_SEALED_LEN {
            return Err(OpenError::TooLong);
        }
        let plaintext = key
            .open(INFO, &[], sealed)
            .map_err(|_| OpenError::Decrypt)?;

        // Split the plaintext into the header and the pictures' bytes.
        let (header_len, rest) = plaintext
            .split_first_chunk::<PREFIX_LEN>()
            .ok_or(OpenError::Malformed)?;
        let header_len = u32::from_be_bytes(*header_len) as usize;
        let (header, mut data) = rest
            .split_at_checked(header_len)
            .ok_or(OpenError::Malformed)?;

        let Version { v } =
            serde_json::from_slice(header).map_err(|_| OpenError::Malformed)?;
        if v > VERSION {
            return Err(OpenError::Newer(v));
        }
        if v != VERSION {
            return Err(OpenError::Malformed);
        }
        let header = serde_json::from_slice::<Header<'_>>(header)
            .map_err(|_| OpenError::Malformed)?;

        // The pictures' lengths must add up to what is there.
        let lens = header
            .pictures
            .iter()
            .map(|picture| usize::try_from(picture.len).ok())
            .collect::<Option<Vec<_>>>()
            .ok_or(OpenError::Malformed)?;
        let total = lens
            .iter()
            .try_fold(0usize, |total, len| total.checked_add(*len));
        if total != Some(data.len()) {
            return Err(OpenError::Malformed);
        }

        let pictures = header
            .pictures
            .into_iter()
            .zip(lens)
            .map(|(picture, len)| {
                let (bytes, rest) = data.split_at(len);
                data = rest;
                FeedbackPicture {
                    name: picture.name.into_owned(),
                    media_type: picture.media_type.into_owned(),
                    data: bytes.to_vec(),
                }
            })
            .collect();
        Ok(Self {
            text: header.text.into_owned(),
            software: header.software.into_owned(),
            chat: header.chat.map(Cow::into_owned),
            pictures,
        })
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_crypto::rng::FastRng;
    use serde_json::json;

    use super::*;

    fn key_pair(byte: u8) -> hpke::KeyPair {
        hpke::KeyPair::from_seed(&[byte; 32])
    }

    fn feedback() -> Feedback {
        Feedback {
            text: "The reply stopped halfway.\nIt said \"done\".".to_owned(),
            software: Software::this_build(Software::WEB, "web"),
            chat: Some(FeedbackChat {
                id: ChatId::from_array([7; 16]),
                title: "Trip to Lisbon".to_owned(),
                model: Some(ModelId("lexe/fast".to_owned())),
                export: "# Trip to Lisbon\n\nHi".to_owned(),
            }),
            pictures: vec![
                FeedbackPicture {
                    name: "shot 1.png".to_owned(),
                    media_type: "image/png".to_owned(),
                    data: vec![1; 300],
                },
                FeedbackPicture {
                    name: "../shot 2.jpg".to_owned(),
                    media_type: "image/jpeg".to_owned(),
                    data: vec![2; 5],
                },
            ],
        }
    }

    fn seal(feedback: &Feedback, key: &hpke::KeyPair) -> Vec<u8> {
        let mut rng = FastRng::from_u64(1);
        feedback.seal(&mut rng, key.public_key()).unwrap()
    }

    /// Seals a plaintext of `header` and then `data`, as no client might.
    fn seal_raw(header: &[u8], data: &[u8]) -> Vec<u8> {
        let mut plaintext = (header.len() as u32).to_be_bytes().to_vec();
        plaintext.extend_from_slice(header);
        plaintext.extend_from_slice(data);
        seal_plaintext(&plaintext)
    }

    fn seal_plaintext(plaintext: &[u8]) -> Vec<u8> {
        let mut rng = FastRng::from_u64(1);
        key_pair(1)
            .public_key()
            .seal(&mut rng, INFO, &[], plaintext)
            .unwrap()
    }

    fn open(sealed: &[u8]) -> Result<Feedback, OpenError> {
        Feedback::open(&key_pair(1), sealed)
    }

    /// A version 1 header with pictures of `lens`.
    fn header(lens: &[u64]) -> Vec<u8> {
        let pictures = lens
            .iter()
            .map(|len| json!({"name": "a.png", "media_type": "image/png", "len": len}))
            .collect::<Vec<_>>();
        serde_json::to_vec(&json!({
            "v": 1,
            "text": "hi",
            "software": "web/0.1.0 (web)",
            "chat": null,
            "pictures": pictures,
        }))
        .unwrap()
    }

    #[test]
    fn opens_what_it_sealed() {
        let feedback = feedback();
        let sealed = seal(&feedback, &key_pair(1));
        assert_eq!(open(&sealed).unwrap(), feedback);

        let bare = Feedback {
            text: "Hi".to_owned(),
            chat: None,
            pictures: vec![],
            ..feedback
        };
        assert_eq!(open(&seal(&bare, &key_pair(1))).unwrap(), bare);
    }

    #[test]
    fn opens_only_with_its_key() {
        let sealed = seal(&feedback(), &key_pair(1));
        let err = Feedback::open(&key_pair(2), &sealed).unwrap_err();
        assert_eq!(err, OpenError::Decrypt);

        // Another use's sealing doesn't open as a feedback's.
        let mut rng = FastRng::from_u64(1);
        let other = key_pair(1)
            .public_key()
            .seal(&mut rng, b"another use", &[], &header(&[]))
            .unwrap();
        assert_eq!(open(&other).unwrap_err(), OpenError::Decrypt);
    }

    #[test]
    fn refuses_tampering() {
        let sealed = seal(&feedback(), &key_pair(1));
        for i in [0, 40, sealed.len() / 2, sealed.len() - 1] {
            let mut tampered = sealed.clone();
            tampered[i] ^= 1;
            assert_eq!(open(&tampered).unwrap_err(), OpenError::Decrypt);
        }
        let truncated = &sealed[..sealed.len() - 1];
        assert_eq!(open(truncated).unwrap_err(), OpenError::Decrypt);
        assert_eq!(open(&[]).unwrap_err(), OpenError::Decrypt);
    }

    #[test]
    fn refuses_too_long() {
        // Fill the first picture so that the sealed feedback is just at the
        // most, its length's digits included.
        let mut feedback = feedback();
        feedback.pictures[0].data.clear();
        let room = MAX_SEALED_LEN - seal(&feedback, &key_pair(1)).len();
        let digits = room.to_string().len() - 1;
        feedback.pictures[0].data = vec![0; room - digits];
        let sealed = seal(&feedback, &key_pair(1));
        assert_eq!(sealed.len(), MAX_SEALED_LEN);
        assert_eq!(open(&sealed).unwrap(), feedback);

        feedback.pictures[1].data.push(0);
        let mut rng = FastRng::from_u64(1);
        let err = feedback
            .seal(&mut rng, key_pair(1).public_key())
            .unwrap_err();
        let len = MAX_SEALED_LEN + 1;
        let max = MAX_SEALED_LEN;
        assert_eq!(err, SealError::TooLong(TooLong { len, max }));

        let over = vec![0; MAX_SEALED_LEN + 1];
        assert_eq!(open(&over).unwrap_err(), OpenError::TooLong);
    }

    #[test]
    fn refuses_a_header_past_the_end() {
        assert_eq!(
            open(&seal_plaintext(&[])).unwrap_err(),
            OpenError::Malformed
        );
        assert_eq!(
            open(&seal_plaintext(&[0, 0, 0])).unwrap_err(),
            OpenError::Malformed,
        );

        let header = header(&[]);
        let mut plaintext = (header.len() as u32 + 1).to_be_bytes().to_vec();
        plaintext.extend_from_slice(&header);
        let err = open(&seal_plaintext(&plaintext)).unwrap_err();
        assert_eq!(err, OpenError::Malformed);

        let mut plaintext = u32::MAX.to_be_bytes().to_vec();
        plaintext.extend_from_slice(&header);
        let err = open(&seal_plaintext(&plaintext)).unwrap_err();
        assert_eq!(err, OpenError::Malformed);
    }

    #[test]
    fn refuses_lengths_that_dont_add_up() {
        let data = [1u8; 10];
        assert!(open(&seal_raw(&header(&[4, 6]), &data)).is_ok());

        for lens in [&[4, 5][..], &[4, 7], &[], &[11], &[u64::MAX, 11]] {
            let err = open(&seal_raw(&header(lens), &data)).unwrap_err();
            assert_eq!(err, OpenError::Malformed, "{lens:?}");
        }
        // Lengths whose sum overflows.
        let lens = [u64::MAX / 2 + 1, u64::MAX / 2 + 1, 10];
        let err = open(&seal_raw(&header(&lens), &data)).unwrap_err();
        assert_eq!(err, OpenError::Malformed);
    }

    #[test]
    fn refuses_unknown_layouts() {
        let newer = br#"{"v": 2, "anything": "else"}"#;
        assert_eq!(
            open(&seal_raw(newer, &[])).unwrap_err(),
            OpenError::Newer(2)
        );

        for header in [&br#"{"v": 0}"#[..], b"{}", b"[1]", b"not json", b""] {
            let err = open(&seal_raw(header, &[])).unwrap_err();
            assert_eq!(err, OpenError::Malformed);
        }
        let mut no_text =
            serde_json::from_slice::<serde_json::Value>(&header(&[])).unwrap();
        no_text.as_object_mut().unwrap().remove("text");
        let no_text = serde_json::to_vec(&no_text).unwrap();
        let err = open(&seal_raw(&no_text, &[])).unwrap_err();
        assert_eq!(err, OpenError::Malformed);
    }

    #[test]
    fn ignores_fields_it_doesnt_know() {
        let mut header =
            serde_json::from_slice::<serde_json::Value>(&header(&[3])).unwrap();
        header["mood"] = json!("cheerful");
        header["pictures"][0]["width"] = json!(1280);
        let header = serde_json::to_vec(&header).unwrap();
        let feedback = open(&seal_raw(&header, &[5; 3])).unwrap();
        assert_eq!(feedback.text, "hi");
        assert_eq!(feedback.pictures[0].data, [5; 3]);
    }

    #[test]
    fn keys_are_keys() {
        let prod = PROD_KEY.unwrap();
        for key in [DEV_KEY, STAGING_KEY, prod] {
            let key = hpke::PublicKey::from_array(key);
            let mut rng = FastRng::from_u64(1);
            assert!(feedback().seal(&mut rng, &key).is_ok());
        }
        assert_ne!(DEV_KEY, STAGING_KEY);
        assert_ne!(STAGING_KEY, prod);
        assert_ne!(DEV_KEY, prod);
    }
}
