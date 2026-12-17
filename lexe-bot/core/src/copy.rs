//! The copies a device keeps of files on the account's cloud homes, sealed
//! under the [`CopyKey`]. A copy is a head, which says what it is of, and a
//! body, its bytes: each is sealed apart, so that a client lists its copies
//! without reading them, and neither opens as the other, nor as another
//! copy's.

use lexe_byte_array::ByteArray;
use lexe_crypto::{aes::AesMasterKey, rng::Crng};
use secrecy::{ExposeSecret, Secret};

use crate::{
    ids::CopyId,
    keys::BotSeed,
    seal::{self, OpenError, TooLong},
};

/// The most a sealed part of a copy may take: the largest file a device
/// copies, [`MAX_COPY_LEN`](crate::session::MAX_COPY_LEN), and its padding.
const MAX_SEALED_LEN: usize = 40 * 1024 * 1024;

/// Seals and opens the copies of one account's files.
pub struct CopyKey(AesMasterKey);

/// Which part of a copy is sealed.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum CopyPart {
    Head,
    Body,
}

impl CopyKey {
    /// The HKDF info under `S`.
    const LABEL: &[u8] = b"copy key";

    pub fn derive(seed: &BotSeed) -> Self {
        let key = Secret::new(seed.derive(Self::LABEL));
        Self(AesMasterKey::new(key.expose_secret()))
    }

    /// `data`, sealed as `part` of copy `id`.
    pub fn seal<R: Crng>(
        &self,
        rng: &mut R,
        id: &CopyId,
        part: CopyPart,
        data: &[u8],
    ) -> Result<Vec<u8>, TooLong> {
        let aad = [part.aad(), id.as_slice()];
        seal::seal(&self.0, rng, &aad, data, MAX_SEALED_LEN)
    }

    /// What `sealed` holds, if it was sealed as `part` of copy `id`.
    pub fn open(
        &self,
        id: &CopyId,
        part: CopyPart,
        sealed: &[u8],
    ) -> Result<Vec<u8>, OpenError> {
        let aad = [part.aad(), id.as_slice()];
        seal::open(&self.0, &aad, sealed, MAX_SEALED_LEN)
    }
}

impl CopyPart {
    /// Its associated data, before the copy's id.
    fn aad(self) -> &'static [u8] {
        match self {
            Self::Head => b"lexe.bot/copy-head/v1",
            Self::Body => b"lexe.bot/copy-body/v1",
        }
    }
}

#[cfg(test)]
mod test {
    use lexe_crypto::rng::FastRng;

    use super::*;
    use crate::session::MAX_COPY_LEN;

    #[test]
    fn a_part_opens_only_as_itself() {
        let mut rng = FastRng::from_u64(1);
        let seed = BotSeed::from_rng(&mut rng);
        let key = CopyKey::derive(&seed);
        let [id, other] = [(); 2].map(|()| CopyId::from_rng(&mut rng));
        let body = key.seal(&mut rng, &id, CopyPart::Body, b"notes").unwrap();

        // The same account's key, derived again, opens it.
        let key = CopyKey::derive(&seed);
        assert_eq!(key.open(&id, CopyPart::Body, &body).unwrap(), b"notes");

        let refused = Err(OpenError::Decrypt);
        assert_eq!(key.open(&id, CopyPart::Head, &body), refused);
        assert_eq!(key.open(&other, CopyPart::Body, &body), refused);
        let stranger = CopyKey::derive(&BotSeed::from_rng(&mut rng));
        assert_eq!(stranger.open(&id, CopyPart::Body, &body), refused);
    }

    #[test]
    fn the_largest_copy_seals() {
        let mut rng = FastRng::from_u64(1);
        let key = CopyKey::derive(&BotSeed::from_rng(&mut rng));
        let id = CopyId::from_rng(&mut rng);
        let data = vec![7; MAX_COPY_LEN as usize];
        let sealed = key.seal(&mut rng, &id, CopyPart::Body, &data).unwrap();
        assert!(key.open(&id, CopyPart::Body, &sealed).unwrap() == data);
    }
}
