//! Identifiers. Most are 16 random bytes, serialized as 32-character hex
//! strings. Whoever creates the thing draws its id, so devices and homes can
//! name what they write before the server has seen it. The server assigns
//! the account number, and a blob is named by its hash.

use std::{fmt, str::FromStr};

use lexe_byte_array::ByteArray;
use lexe_crypto::rng::{Crng, RngExt};
use lexe_serde::hexstr_or_bytes;
use serde::{Deserialize, Deserializer, Serialize, de};

/// An account: a random 10-digit number the server assigns, shown as
/// `1234 567 890`. It names the account to the user, in support and in
/// billing, and is never a credential. Serialized as a JSON number.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize)]
pub struct AccountNumber(u64);

/// A home: one `lexebot`, on a lexe.cloud desktop or on the user's machine.
/// It writes to the log as the [`WriterId`] with the same bytes.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct HomeId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A chat. The device that asks for it draws the id, so that its next
/// requests can name the chat before its home answers.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct ChatId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A node in the tree of a chat's messages and tool calls.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct NodeId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// Whoever wrote a log record: a device, which draws its id once per
/// install, or a home, which writes as its [`HomeId`].
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct WriterId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A routine: a prompt a home runs on a schedule.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct RoutineId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A connection to the user's mail or calendar, which its home draws.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct ConnectionId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A flow that connects the user's mail or calendar, which the device that
/// starts it draws.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct ConnectFlowId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A sealed blob's name: the SHA-256 of its ciphertext, which the server
/// checks.
/// Serialized as a 64-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct BlobHash(#[serde(with = "hexstr_or_bytes")] [u8; 32]);

/// A model, as the provider names it, e.g. `deepseek-v4.1-flash`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModelId(pub String);

/// A string that is not a 10-digit account number.
#[derive(Debug, thiserror::Error)]
#[error("Not a 10-digit account number")]
pub struct InvalidAccountNumber;

impl AccountNumber {
    const MIN: u64 = 1_000_000_000;
    const MAX: u64 = 9_999_999_999;

    /// `number`, if it has 10 digits.
    pub fn new(number: u64) -> Result<Self, InvalidAccountNumber> {
        if (Self::MIN..=Self::MAX).contains(&number) {
            Ok(Self(number))
        } else {
            Err(InvalidAccountNumber)
        }
    }

    /// A fresh number, for the server to assign.
    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self(rng.gen_range_u64(Self::MIN..Self::MAX + 1))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

/// `1234 567 890`.
impl fmt::Display for AccountNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.0.to_string();
        let (first, rest) = digits.split_at(4);
        let (second, third) = rest.split_at(3);
        write!(f, "{first} {second} {third}")
    }
}

impl fmt::Debug for AccountNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AccountNumber({self})")
    }
}

/// Ten digits, grouped by spaces or not, as a user might type them.
impl FromStr for AccountNumber {
    type Err = InvalidAccountNumber;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let digits = s.chars().filter(|c| *c != ' ').collect::<String>();
        let all_digits =
            digits.len() == 10 && digits.bytes().all(|b| b.is_ascii_digit());
        if !all_digits {
            return Err(InvalidAccountNumber);
        }
        digits
            .parse()
            .map_err(|_| InvalidAccountNumber)
            .and_then(Self::new)
    }
}

impl<'de> Deserialize<'de> for AccountNumber {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

impl From<HomeId> for WriterId {
    fn from(home: HomeId) -> Self {
        Self(home.0)
    }
}

impl From<&str> for ModelId {
    fn from(model: &str) -> Self {
        Self(model.to_owned())
    }
}

impl fmt::Display for ModelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// `from_rng` for the ids of 16 random bytes.
macro_rules! impl_from_rng {
    ($($id:ident),*) => {
        $(
            impl $id {
                /// A fresh id.
                pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
                    Self(rng.gen_bytes())
                }
            }
        )*
    };
}

impl_from_rng!(
    HomeId,
    ChatId,
    NodeId,
    WriterId,
    RoutineId,
    ConnectionId,
    ConnectFlowId
);

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(HomeId, 16);
lexe_byte_array::impl_byte_array!(ChatId, 16);
lexe_byte_array::impl_byte_array!(NodeId, 16);
lexe_byte_array::impl_byte_array!(WriterId, 16);
lexe_byte_array::impl_byte_array!(RoutineId, 16);
lexe_byte_array::impl_byte_array!(ConnectionId, 16);
lexe_byte_array::impl_byte_array!(ConnectFlowId, 16);
lexe_byte_array::impl_byte_array!(BlobHash, 32);

lexe_byte_array::impl_fromstr_fromhex!(HomeId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ChatId, 16);
lexe_byte_array::impl_fromstr_fromhex!(NodeId, 16);
lexe_byte_array::impl_fromstr_fromhex!(WriterId, 16);
lexe_byte_array::impl_fromstr_fromhex!(RoutineId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ConnectionId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ConnectFlowId, 16);
lexe_byte_array::impl_fromstr_fromhex!(BlobHash, 32);

lexe_byte_array::impl_debug_display_as_hex!(HomeId);
lexe_byte_array::impl_debug_display_as_hex!(ChatId);
lexe_byte_array::impl_debug_display_as_hex!(NodeId);
lexe_byte_array::impl_debug_display_as_hex!(WriterId);
lexe_byte_array::impl_debug_display_as_hex!(RoutineId);
lexe_byte_array::impl_debug_display_as_hex!(ConnectionId);
lexe_byte_array::impl_debug_display_as_hex!(ConnectFlowId);
lexe_byte_array::impl_debug_display_as_hex!(BlobHash);

#[cfg(test)]
mod test {
    use lexe_crypto::rng::FastRng;

    use super::*;

    #[test]
    fn ids_round_trip_as_hex() {
        let id = ChatId::from_array([0xab; 16]);
        let s = id.to_string();
        assert_eq!(s, "ab".repeat(16));
        assert_eq!(ChatId::from_str(&s).unwrap(), id);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(json, format!("\"{s}\""));
        assert_eq!(serde_json::from_str::<ChatId>(&json).unwrap(), id);

        let hash = BlobHash::from_array([0xcd; 32]);
        let json = serde_json::to_string(&hash).unwrap();
        assert_eq!(json, format!("\"{}\"", "cd".repeat(32)));
        assert_eq!(serde_json::from_str::<BlobHash>(&json).unwrap(), hash);
        serde_json::from_str::<BlobHash>(&format!("\"{}\"", "cd".repeat(16)))
            .unwrap_err();

        let model = ModelId::from("deepseek-v4.1-flash");
        let json = serde_json::to_string(&model).unwrap();
        assert_eq!(json, "\"deepseek-v4.1-flash\"");
        assert_eq!(serde_json::from_str::<ModelId>(&json).unwrap(), model);
    }

    #[test]
    fn a_home_writes_as_its_own_id() {
        let home = HomeId::from_array([7; 16]);
        assert_eq!(WriterId::from(home).as_array(), home.as_array());
    }

    #[test]
    fn account_numbers_have_ten_digits() {
        let number = AccountNumber::new(1_234_567_890).unwrap();
        assert_eq!(number.to_string(), "1234 567 890");
        assert_eq!(format!("{number:?}"), "AccountNumber(1234 567 890)");
        assert_eq!(serde_json::to_string(&number).unwrap(), "1234567890");
        let parsed = serde_json::from_str::<AccountNumber>("1234567890");
        assert_eq!(parsed.unwrap(), number);

        for s in ["1234 567 890", "1234567890", " 1234 5678 90 "] {
            assert_eq!(AccountNumber::from_str(s).unwrap(), number, "{s}");
        }
        for s in ["", "123456789", "12345678901", "0123456789", "123456789a"] {
            AccountNumber::from_str(s).unwrap_err();
        }
        for n in [0, 999_999_999, 10_000_000_000] {
            AccountNumber::new(n).unwrap_err();
            serde_json::from_str::<AccountNumber>(&n.to_string()).unwrap_err();
        }

        let mut rng = FastRng::from_u64(1);
        for _ in 0..1000 {
            let number = AccountNumber::from_rng(&mut rng);
            assert_eq!(AccountNumber::new(number.get()).unwrap(), number);
        }
    }
}
