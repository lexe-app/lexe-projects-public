//! Identifiers. Most are 16 random bytes, serialized as 32-character hex
//! strings. Whoever creates the thing draws its id, so devices and homes can
//! name what they write before the server has seen it. The server assigns
//! the account number, and a blob is named by its hash.

use std::{fmt, str::FromStr};

use lexe_byte_array::ByteArray;
use lexe_crypto::rng::{Crng, RngExt};
use lexe_serde::hexstr_or_bytes;
use lexe_sha256::sha256;
use serde::{Deserialize, Deserializer, Serialize, de};

/// An account: a 10-digit number the server assigns, shown as
/// `1234 567 894`. It names the account to the user, in support and in
/// billing, and is never a credential. Serialized as a JSON number.
///
/// The first nine digits are random, and the tenth is their Damm check
/// digit, so that a person's typo is caught before anything is sent. Only
/// what a person types is checked ([`FromStr`]): a number from the server
/// is taken whatever its tenth digit, so that the server may number
/// accounts another way, which older clients must then still read.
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

/// A connector to a service's MCP server, which its home draws.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct ConnectorId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A flow that connects the user's mail or calendar, which the device that
/// starts it draws.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct ConnectFlowId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// An upload of a file to a home's computer, which the device that starts
/// it draws.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct UploadId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A copy of a home's file that a device keeps, which that device draws.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct CopyId(#[serde(with = "hexstr_or_bytes")] [u8; 16]);

/// A sealed blob's name: the SHA-256 of its ciphertext, which the server
/// checks.
/// Serialized as a 64-character hex string.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct BlobHash(#[serde(with = "hexstr_or_bytes")] [u8; 32]);

/// The SHA-256 of a file on a home's computer, or of the copy of one.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
pub struct FileHash(#[serde(with = "hexstr_or_bytes")] [u8; 32]);

/// A model, as the provider names it, e.g. `deepseek-v4.1-flash`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct ModelId(pub String);

/// A reasoning effort, as the provider names it, e.g. `high`.
#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct Effort(pub String);

/// Why a string or number is not an account number.
#[derive(Copy, Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidAccountNumber {
    #[error("Not a 10-digit account number")]
    NotTenDigits,
    /// Ten digits whose last isn't the check digit of the nine before it,
    /// as after a typo.
    #[error("That isn't a lexe.bot account number: check it for a typo")]
    Typo,
}

impl AccountNumber {
    const MIN: u64 = 1_000_000_000;
    const MAX: u64 = 9_999_999_999;

    /// `number`, if it has 10 digits, whatever its check digit.
    pub fn new(number: u64) -> Result<Self, InvalidAccountNumber> {
        if (Self::MIN..=Self::MAX).contains(&number) {
            Ok(Self(number))
        } else {
            Err(InvalidAccountNumber::NotTenDigits)
        }
    }

    /// A fresh number, with its check digit, for the server to assign.
    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        let nine = rng.gen_range_u64(Self::MIN / 10..Self::MAX / 10 + 1);
        Self::from_first_nine(nine).expect("Nine digits")
    }

    /// The number whose first nine digits are `nine`, and whose tenth is
    /// their check digit, as for a test's own numbers.
    pub fn from_first_nine(nine: u64) -> Result<Self, InvalidAccountNumber> {
        let check = u64::from(damm::check_digit(nine));
        Self::new(nine.saturating_mul(10).saturating_add(check))
    }

    /// Ten digits, grouped by spaces or not, whatever their check digit:
    /// a number as the server's own records hold it. What a person types
    /// goes through [`FromStr`], which checks it.
    pub fn from_digits(s: &str) -> Result<Self, InvalidAccountNumber> {
        let digits = s.chars().filter(|c| *c != ' ').collect::<String>();
        let all_digits =
            digits.len() == 10 && digits.bytes().all(|b| b.is_ascii_digit());
        if !all_digits {
            return Err(InvalidAccountNumber::NotTenDigits);
        }
        digits
            .parse()
            .map_err(|_| InvalidAccountNumber::NotTenDigits)
            .and_then(Self::new)
    }

    pub fn get(self) -> u64 {
        self.0
    }

    /// Whether its tenth digit is the check digit of the nine before it.
    fn checks(self) -> bool {
        u64::from(damm::check_digit(self.0 / 10)) == self.0 % 10
    }
}

/// `1234 567 894`.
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

/// Ten digits, grouped by spaces or not, as a person might type them,
/// refused as a [`InvalidAccountNumber::Typo`] unless the tenth checks the
/// nine before it.
impl FromStr for AccountNumber {
    type Err = InvalidAccountNumber;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let number = Self::from_digits(s)?;
        match number.checks() {
            true => Ok(number),
            false => Err(InvalidAccountNumber::Typo),
        }
    }
}

impl<'de> Deserialize<'de> for AccountNumber {
    fn deserialize<D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Self, D::Error> {
        Self::new(u64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

impl FileHash {
    /// The hash of `data`.
    pub fn of(data: &[u8]) -> Self {
        Self(sha256::digest(data).to_array())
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

impl From<&str> for Effort {
    fn from(effort: &str) -> Self {
        Self(effort.to_owned())
    }
}

impl fmt::Display for Effort {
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
    ConnectorId,
    ConnectFlowId,
    UploadId,
    CopyId
);

// --- Boilerplate: ByteArray / FromStr / Display / Debug --- //

lexe_byte_array::impl_byte_array!(HomeId, 16);
lexe_byte_array::impl_byte_array!(ChatId, 16);
lexe_byte_array::impl_byte_array!(NodeId, 16);
lexe_byte_array::impl_byte_array!(WriterId, 16);
lexe_byte_array::impl_byte_array!(RoutineId, 16);
lexe_byte_array::impl_byte_array!(ConnectionId, 16);
lexe_byte_array::impl_byte_array!(ConnectorId, 16);
lexe_byte_array::impl_byte_array!(ConnectFlowId, 16);
lexe_byte_array::impl_byte_array!(UploadId, 16);
lexe_byte_array::impl_byte_array!(CopyId, 16);
lexe_byte_array::impl_byte_array!(BlobHash, 32);
lexe_byte_array::impl_byte_array!(FileHash, 32);

lexe_byte_array::impl_fromstr_fromhex!(HomeId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ChatId, 16);
lexe_byte_array::impl_fromstr_fromhex!(NodeId, 16);
lexe_byte_array::impl_fromstr_fromhex!(WriterId, 16);
lexe_byte_array::impl_fromstr_fromhex!(RoutineId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ConnectionId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ConnectorId, 16);
lexe_byte_array::impl_fromstr_fromhex!(ConnectFlowId, 16);
lexe_byte_array::impl_fromstr_fromhex!(UploadId, 16);
lexe_byte_array::impl_fromstr_fromhex!(CopyId, 16);
lexe_byte_array::impl_fromstr_fromhex!(BlobHash, 32);
lexe_byte_array::impl_fromstr_fromhex!(FileHash, 32);

lexe_byte_array::impl_debug_display_as_hex!(HomeId);
lexe_byte_array::impl_debug_display_as_hex!(ChatId);
lexe_byte_array::impl_debug_display_as_hex!(NodeId);
lexe_byte_array::impl_debug_display_as_hex!(WriterId);
lexe_byte_array::impl_debug_display_as_hex!(RoutineId);
lexe_byte_array::impl_debug_display_as_hex!(ConnectionId);
lexe_byte_array::impl_debug_display_as_hex!(ConnectorId);
lexe_byte_array::impl_debug_display_as_hex!(ConnectFlowId);
lexe_byte_array::impl_debug_display_as_hex!(UploadId);
lexe_byte_array::impl_debug_display_as_hex!(CopyId);
lexe_byte_array::impl_debug_display_as_hex!(BlobHash);
lexe_byte_array::impl_debug_display_as_hex!(FileHash);

/// The Damm check digit, which catches every single wrong digit and every
/// swap of two neighbouring digits: H. Michael Damm, "Total
/// anti-symmetrische Quasigruppen", doctoral thesis, Philipps-Universität
/// Marburg, 2004.
mod damm {
    /// The thesis's totally anti-symmetric quasigroup of order 10, as
    /// Wikipedia's "Damm algorithm" and python-stdnum's `stdnum.damm` print
    /// it: row by interim digit, column by the next digit.
    const TABLE: [[u8; 10]; 10] = [
        [0, 3, 1, 7, 5, 9, 8, 6, 4, 2],
        [7, 0, 9, 2, 1, 5, 4, 8, 6, 3],
        [4, 2, 0, 6, 8, 7, 1, 3, 5, 9],
        [1, 7, 5, 0, 9, 8, 3, 4, 2, 6],
        [6, 1, 2, 3, 0, 4, 5, 9, 7, 8],
        [3, 6, 7, 4, 2, 0, 9, 5, 8, 1],
        [5, 8, 6, 9, 7, 2, 0, 1, 3, 4],
        [8, 9, 4, 5, 3, 6, 2, 0, 1, 7],
        [9, 4, 3, 8, 6, 1, 7, 2, 0, 5],
        [2, 5, 8, 1, 4, 3, 6, 7, 9, 0],
    ];

    /// The check digit of `number`'s decimal digits.
    pub(super) fn check_digit(number: u64) -> u8 {
        let digits = number.to_string();
        digits.bytes().fold(0, |interim, digit| {
            TABLE[usize::from(interim)][usize::from(digit - b'0')]
        })
    }
}

#[cfg(test)]
mod test {
    use std::collections::BTreeSet;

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

        let effort = Effort::from("high");
        let json = serde_json::to_string(&effort).unwrap();
        assert_eq!(json, "\"high\"");
        assert_eq!(serde_json::from_str::<Effort>(&json).unwrap(), effort);
    }

    #[test]
    fn a_home_writes_as_its_own_id() {
        let home = HomeId::from_array([7; 16]);
        assert_eq!(WriterId::from(home).as_array(), home.as_array());
    }

    #[test]
    fn account_numbers_have_ten_digits() {
        let number = AccountNumber::new(1_234_567_894).unwrap();
        assert_eq!(number.to_string(), "1234 567 894");
        assert_eq!(format!("{number:?}"), "AccountNumber(1234 567 894)");
        assert_eq!(serde_json::to_string(&number).unwrap(), "1234567894");
        let parsed = serde_json::from_str::<AccountNumber>("1234567894");
        assert_eq!(parsed.unwrap(), number);

        for s in ["1234 567 894", "1234567894", " 1234 5678 94 "] {
            assert_eq!(AccountNumber::from_str(s).unwrap(), number, "{s}");
            assert_eq!(AccountNumber::from_digits(s).unwrap(), number, "{s}");
        }
        let not_ten = Err(InvalidAccountNumber::NotTenDigits);
        for s in ["", "123456789", "12345678941", "0123456789", "123456789a"] {
            assert_eq!(AccountNumber::from_str(s), not_ten, "{s}");
            assert_eq!(AccountNumber::from_digits(s), not_ten, "{s}");
        }
        for n in [0, 999_999_999, 10_000_000_000] {
            assert_eq!(AccountNumber::new(n), not_ten);
            serde_json::from_str::<AccountNumber>(&n.to_string()).unwrap_err();
        }
    }

    /// Values from python-stdnum 2.2's `stdnum.damm.calc_check_digit`,
    /// apart from this code; 572's is the worked example of Wikipedia's
    /// "Damm algorithm".
    #[test]
    fn check_digits_are_damms() {
        let known = [
            (572, 4),
            (100_000_000, 5),
            (111_111_111, 0),
            (123_456_789, 4),
            (271_828_182, 8),
            (314_159_265, 2),
            (424_242_424, 3),
            (500_572_991, 0),
            (555_555_555, 8),
            (700_000_000, 4),
            (896_452_929, 4),
            (985_544_710, 9),
            (987_654_321, 5),
            (999_999_999, 0),
        ];
        for (number, check) in known {
            assert_eq!(damm::check_digit(number), check, "{number}");
        }

        let number = AccountNumber::from_first_nine(123_456_789);
        assert_eq!(number.map(AccountNumber::get), Ok(1_234_567_894));
        let not_ten = Err(InvalidAccountNumber::NotTenDigits);
        assert_eq!(AccountNumber::from_first_nine(99_999_999), not_ten);
        assert_eq!(AccountNumber::from_first_nine(1_000_000_000), not_ten);
    }

    /// Typed, every single wrong digit and every swap of two neighbouring
    /// digits of a valid number is refused as a typo: of one number, every
    /// one, and of many, a sample.
    #[test]
    fn typos_are_refused() {
        let refused = |number: AccountNumber| {
            for typo in typos(number) {
                let expected = match typo.starts_with('0') {
                    true => InvalidAccountNumber::NotTenDigits,
                    false => InvalidAccountNumber::Typo,
                };
                let parsed = AccountNumber::from_str(&typo);
                assert_eq!(parsed, Err(expected), "{typo}");
            }
        };

        refused(AccountNumber::new(1_234_567_894).unwrap());
        let mut rng = FastRng::from_u64(2);
        for _ in 0..200 {
            refused(AccountNumber::from_rng(&mut rng));
        }
    }

    /// Each number one wrong digit, or one swap of two different neighbours,
    /// away from `number`.
    fn typos(number: AccountNumber) -> Vec<String> {
        let digits = number.get().to_string().into_bytes();
        let mut typos = Vec::new();
        for i in 0..10 {
            for wrong in (b'0'..=b'9').filter(|d| *d != digits[i]) {
                let mut typo = digits.clone();
                typo[i] = wrong;
                typos.push(typo);
            }
        }
        for i in (0..9).filter(|i| digits[*i] != digits[i + 1]) {
            let mut typo = digits.clone();
            typo.swap(i, i + 1);
            typos.push(typo);
        }
        typos
            .into_iter()
            .map(|typo| String::from_utf8(typo).unwrap())
            .collect()
    }

    /// A number from the server is read whatever its tenth digit, as a later
    /// server's numbering would be, and shown; typed, it is a typo.
    #[test]
    fn a_number_from_the_server_is_never_checked() {
        let json = "1234567890";
        let number = serde_json::from_str::<AccountNumber>(json).unwrap();
        assert_eq!(number.get(), 1_234_567_890);
        assert_eq!(number.to_string(), "1234 567 890");
        assert_eq!(AccountNumber::new(1_234_567_890), Ok(number));
        assert_eq!(AccountNumber::from_digits("1234 567 890"), Ok(number));
        let typed = AccountNumber::from_str("1234 567 890");
        assert_eq!(typed, Err(InvalidAccountNumber::Typo));
    }

    #[test]
    fn fresh_numbers_are_valid_and_in_range() {
        let mut rng = FastRng::from_u64(1);
        let mut first_digits = BTreeSet::new();
        for _ in 0..10_000 {
            let number = AccountNumber::from_rng(&mut rng);
            assert_eq!(AccountNumber::new(number.get()), Ok(number));
            let typed = AccountNumber::from_str(&number.to_string());
            assert_eq!(typed, Ok(number));
            first_digits.insert(number.get() / 1_000_000_000);
        }
        assert_eq!(first_digits, (1..=9).collect());
    }
}
