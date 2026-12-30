//! An encrypted copy of a file, opened with the key in its reader link.
//!
//! Version 1 is a byte of value 1 followed by the lexe_crypto AES v0
//! envelope, under the single AAD segment `lexe.bot/share/v1`. Its
//! plaintext is the file name, title and media type, each as a big-endian
//! u32 byte length followed by UTF-8, then the file's bytes.
//!
//! The AES envelope starts with 0 and 32 random bytes. Those bytes are
//! HKDF-SHA256 info for the per-copy AES-256-GCM key. The salt is
//! `LEXE-REALM::AesMasterKey` padded to 32 bytes with zeros. The IV is
//! 12 zero bytes. The GCM AAD is 0, the 32 random bytes, then the segment
//! count (1), segment length (17) and segment bytes. The counts are BCS
//! ULEB128. The ciphertext ends with the 16-byte tag.

use std::{
    fmt,
    str::{self, FromStr},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lexe_crypto::{
    aes::{self, AesMasterKey},
    rng::{Crng, RngExt},
};
use secrecy::{ExposeSecret, Secret, SecretString, SecretVec};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

use crate::{
    ids::{ChatId, HomeId, NodeId},
    seal::{MAX_BLOB_LEN, TooLong},
};

const ORIGIN: &str = "https://share.lexe.bot/";
const VERSION: u8 = 1;
const AAD: &[&[u8]] = &[b"lexe.bot/share/v1"];
const ENVELOPE_LEN: usize = 1 + aes::encrypted_len(0);

/// The most a sealed share can take, including the envelope and metadata.
pub const MAX_SEALED_LEN: usize = MAX_BLOB_LEN;

/// The independent 32-byte secret for one share.
#[derive(Debug)]
pub struct ShareKey(Secret<[u8; 32]>);

impl ShareKey {
    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self(Secret::new(rng.gen_bytes()))
    }

    pub fn new(bytes: Secret<[u8; 32]>) -> Self {
        Self(bytes)
    }

    fn aes(&self) -> AesMasterKey {
        AesMasterKey::new(self.0.expose_secret())
    }
}

impl Clone for ShareKey {
    fn clone(&self) -> Self {
        Self::new(Secret::new(*self.0.expose_secret()))
    }
}

impl PartialEq for ShareKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.expose_secret() == other.0.expose_secret()
    }
}

impl Eq for ShareKey {}

impl Serialize for ShareKey {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let key =
            SecretString::new(URL_SAFE_NO_PAD.encode(self.0.expose_secret()));
        serializer.serialize_str(key.expose_secret())
    }
}

impl<'de> Deserialize<'de> for ShareKey {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        let key = SecretString::new(String::deserialize(deserializer)?);
        key.expose_secret().parse().map_err(de::Error::custom)
    }
}

impl FromStr for ShareKey {
    type Err = LinkError;

    fn from_str(encoded: &str) -> Result<Self, Self::Err> {
        if encoded.len() != 43 {
            return Err(LinkError::Key);
        }
        let bytes = SecretVec::new(
            URL_SAFE_NO_PAD
                .decode(encoded)
                .map_err(|_| LinkError::Key)?,
        );
        let key = bytes
            .expose_secret()
            .as_slice()
            .try_into()
            .map_err(|_| LinkError::Key)?;
        Ok(Self::new(Secret::new(key)))
    }
}

/// An opaque reader ID assigned by the share service.
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub struct ShareId(String);

/// A published copy in the account's sealed log.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ShareRecord {
    pub home: HomeId,
    pub id: ShareId,
    pub key: ShareKey,
    pub file_name: String,
    /// Unix milliseconds.
    pub published_at: u64,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ShareCall>,
}

impl ShareRecord {
    pub const FIRST_REVISION: u64 = 1;

    pub fn link(&self) -> ShareLink {
        ShareLink {
            id: self.id.clone(),
            key: self.key.clone(),
        }
    }
}

/// The call that obtained approval for this copy.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ShareCall {
    pub chat: ChatId,
    pub call: NodeId,
}

/// A reader link. Keep it secret, including when formatting it for delivery.
#[derive(Clone, Eq, PartialEq)]
pub struct ShareLink {
    pub id: ShareId,
    pub key: ShareKey,
}

impl fmt::Debug for ShareId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ShareId([REDACTED])")
    }
}

impl fmt::Debug for ShareLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ShareLink([REDACTED])")
    }
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum LinkError {
    #[error("Invalid share URL")]
    Url,
    #[error("Invalid share ID")]
    Id,
    #[error("Invalid share key")]
    Key,
}

impl FromStr for ShareId {
    type Err = LinkError;

    fn from_str(id: &str) -> Result<Self, Self::Err> {
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(LinkError::Id);
        }
        Ok(Self(id.to_owned()))
    }
}

impl ShareId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Serialize for ShareId {
    fn serialize<S: Serializer>(
        &self,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ShareId {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(de::Error::custom)
    }
}

impl ShareLink {
    pub fn to_url(&self) -> SecretString {
        let id = self.id.as_str();
        let mut url = format!("{ORIGIN}{id}#k=");
        URL_SAFE_NO_PAD.encode_string(self.key.0.expose_secret(), &mut url);
        SecretString::new(url)
    }
}

impl FromStr for ShareLink {
    type Err = LinkError;

    fn from_str(url: &str) -> Result<Self, Self::Err> {
        let (id, encoded) = url
            .strip_prefix(ORIGIN)
            .and_then(|tail| tail.split_once("#k="))
            .ok_or(LinkError::Url)?;
        Ok(Self {
            id: id.parse()?,
            key: encoded.parse()?,
        })
    }
}

/// Metadata available only to holders of the share key.
#[derive(Eq, PartialEq)]
pub struct Metadata {
    pub file_name: String,
    pub title: String,
    pub media_type: String,
}

impl Metadata {
    fn fields(&self) -> [&str; 3] {
        [&self.file_name, &self.title, &self.media_type]
    }

    fn frame_len(&self) -> usize {
        self.fields().into_iter().fold(0_usize, |len, value| {
            len.saturating_add(size_of::<u32>())
                .saturating_add(value.len())
        })
    }

    /// How many file bytes fit with these fields.
    pub fn max_data_len(&self) -> Option<usize> {
        MAX_SEALED_LEN
            .checked_sub(ENVELOPE_LEN.saturating_add(self.frame_len()))
    }
}

/// A file and its private metadata.
#[derive(Eq, PartialEq)]
pub struct Document {
    pub metadata: Metadata,
    pub data: Vec<u8>,
}

#[derive(Debug, Eq, PartialEq, thiserror::Error)]
pub enum OpenError {
    #[error("Share is too large")]
    TooLong,
    #[error("Unsupported share format")]
    Version,
    #[error("Share does not open with this key")]
    Decrypt,
    #[error("Malformed share document")]
    Document,
}

/// Seal one copy. Every call samples new randomness inside the envelope,
/// so the same share key can encrypt later copies for the same link.
pub fn seal<R: Crng>(
    rng: &mut R,
    key: &ShareKey,
    doc: &Document,
) -> Result<Vec<u8>, TooLong> {
    let len = doc.metadata.frame_len().saturating_add(doc.data.len());
    let sealed_len = ENVELOPE_LEN.saturating_add(len);
    if sealed_len > MAX_SEALED_LEN {
        return Err(TooLong {
            len: sealed_len,
            max: MAX_SEALED_LEN,
        });
    }

    // Reserve space for the leading share version in the same allocation.
    let mut sealed = key.aes().encrypt(rng, AAD, Some(len + 1), &|out| {
        for field in doc.metadata.fields() {
            out.extend_from_slice(&(field.len() as u32).to_be_bytes());
            out.extend_from_slice(field.as_bytes());
        }
        out.extend_from_slice(&doc.data);
    });
    sealed.insert(0, VERSION);
    Ok(sealed)
}

/// Open a sealed copy. Errors never include the key or document.
pub fn open(key: &ShareKey, sealed: &[u8]) -> Result<Document, OpenError> {
    if sealed.len() > MAX_SEALED_LEN {
        return Err(OpenError::TooLong);
    }
    let (&version, sealed) = sealed.split_first().ok_or(OpenError::Decrypt)?;
    if version != VERSION {
        return Err(OpenError::Version);
    }
    let mut data = key
        .aes()
        .decrypt(AAD, sealed.to_vec())
        .map_err(|_| OpenError::Decrypt)?;
    let mut frame = data.as_slice();
    let metadata = Metadata {
        file_name: read_field(&mut frame)?,
        title: read_field(&mut frame)?,
        media_type: read_field(&mut frame)?,
    };
    let prefix = data.len() - frame.len();
    data.drain(..prefix);
    Ok(Document { metadata, data })
}

fn read_field(frame: &mut &[u8]) -> Result<String, OpenError> {
    let (&len, rest) = frame.split_first_chunk().ok_or(OpenError::Document)?;
    let (value, rest) = rest
        .split_at_checked(u32::from_be_bytes(len) as usize)
        .ok_or(OpenError::Document)?;
    *frame = rest;
    str::from_utf8(value)
        .map(str::to_owned)
        .map_err(|_| OpenError::Document)
}

#[cfg(test)]
mod test;
