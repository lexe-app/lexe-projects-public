//! Attaching a machine to the account: `lexebot login` on a machine with no
//! account, approved on a device that is signed in. The two run one Noise
//! handshake through the backend's mailbox, which learns nothing they say,
//! and can't make the device hand the account's secrets to anyone but the
//! machine.
//!
//! The machine draws an [`AttachSecret`] `K`, from which the flow's
//! [`AttachFlow`] id and the handshake's pre-shared key derive, and shows
//! `K` only in its link's fragment. It posts message 1 before it shows the
//! link, and the mailbox takes a flow's id once. So whoever reads the link
//! off the screen can't post in the machine's place, and without the
//! machine's ephemeral key can't read message 2.
//!
//! 1. Handshake: `Noise_NNpsk0_25519_ChaChaPoly_SHA256`, as the agent
//!    session's, the machine initiating, with `K`'s pre-shared key and the
//!    prologue `lexe.bot/attach/v1`.
//! 2. Message 1, machine to device, the handshake's first: [`MachineHello`].
//! 3. Message 2, device to machine, its second: [`DeviceReply`], which carries
//!    the machine's [`MachineKeys`], never the agent secret `A`.
//! 4. Message 3, machine to device, a transport message: [`MachineAnswer`].
//!
//! Each payload is JSON, and each message at most [`AttachMessage::MAX_LEN`]
//! bytes. Both ends are state machines without I/O.

use std::fmt;

use lexe_crypto::{ed25519, rng::Crng};
use lexe_serde::{base64_or_bytes, hexstr_or_bytes};
use secrecy::{ExposeSecret, zeroize::Zeroizing};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use snow::{HandshakeState, TransportState};

use crate::{
    ids::{AccountNumber, HomeId},
    keys::{AgentSecret, AttachSecret, MachineKeys},
    session::noise,
    text,
};

/// A flow's id at the backend's mailbox, which [`AttachSecret`] derives.
/// 64 lowercase hex characters in the API. Its `Debug` shows none of it.
#[derive(Copy, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct AttachFlow(#[serde(with = "hexstr_or_bytes")] [u8; 32]);

/// One of a flow's messages, as the mailbox keeps it: base64 in JSON. Its
/// `Debug` shows its length alone.
#[derive(Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AttachMessage(#[serde(with = "base64_or_bytes")] Vec<u8>);

/// Message 1: the machine asks to be added as home `home`, whose key is
/// `home_pk`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MachineHello {
    pub home: HomeId,
    pub home_pk: ed25519::PublicKey,
    /// Whether the machine takes [`MachineKeys`] in place of `A`.
    // compat: Absent from machines before it, which take `A`.
    #[serde(default)]
    pub keys: bool,
    /// What the machine calls itself. A device shows and registers
    /// [`Self::shown_name`] instead.
    pub name: String,
}

/// Message 2: the device adds the machine to its account `account`, whose
/// key is `account_pk`, hands it the keys a home needs, and asks it to
/// pair the device's own key, `device_pk`. A device sends [`Self::keys`],
/// and refuses a machine whose hello doesn't ask for them.
#[derive(Debug, Serialize, Deserialize)]
pub struct DeviceReply {
    pub account: AccountNumber,
    pub account_pk: ed25519::PublicKey,
    /// The agent secret `A`, which only devices before [`Self::keys`] sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_secret: Option<AgentSecret>,
    pub device_pk: ed25519::PublicKey,
    /// The machine's keys in place of `A`, for a machine whose hello
    /// asks for them ([`MachineHello::keys`]).
    // compat: Absent from devices before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<MachineKeys>,
}

/// Message 3: whether the machine's user typed yes.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MachineAnswer {
    pub accept: bool,
}

/// Why a flow's message was refused, in words that quote none of it.
#[derive(Copy, Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum AttachError {
    /// Another flow's, or made without the link's secret.
    #[error("The message doesn't open with this link")]
    Decrypt,
    #[error("The message isn't one this flow expects")]
    Malformed,
    #[error("The message is over {} bytes", AttachMessage::MAX_LEN)]
    TooLong,
}

/// The machine's end, once it made message 1.
pub struct MachineAttach(Box<HandshakeState>);

/// The machine's end, once it read message 2: it answers.
pub struct MachineAnswering(Box<TransportState>);

/// The device's end, once it read message 1.
pub struct DeviceAttach(Box<HandshakeState>);

/// The device's end, once it made message 2: it reads the answer.
pub struct DeviceAwaiting(Box<TransportState>);

impl AttachFlow {
    /// How long a flow lasts at the mailbox, from its message 1.
    pub const LIFE_SECS: u64 = 10 * 60;

    pub fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for AttachFlow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttachFlow(..)")
    }
}

impl AttachMessage {
    /// The most a message may be: a machine's longest name fits with room.
    pub const MAX_LEN: usize = 1024;

    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for AttachMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AttachMessage({} bytes)", self.0.len())
    }
}

impl MachineHello {
    /// The longest name the backend takes for a home.
    pub const MAX_NAME_CHARS: usize = 64;

    /// The name as a device shows it and registers the home by: a
    /// [`text::label`] of at most [`Self::MAX_NAME_CHARS`]; `None` if
    /// nothing is left.
    pub fn shown_name(&self) -> Option<String> {
        text::label(&self.name, Self::MAX_NAME_CHARS)
    }
}

impl MachineAttach {
    /// Starts the flow of `secret`: message 1, which carries `hello`.
    pub fn start<R: Crng>(
        rng: &mut R,
        secret: &AttachSecret,
        hello: &MachineHello,
    ) -> Result<(Self, AttachMessage), AttachError> {
        let mut handshake = helpers::handshake(rng, secret, true);
        let message = helpers::write(&mut handshake, hello)?;
        Ok((Self(Box::new(handshake)), message))
    }

    /// Reads message 2: the device's reply, and the end that answers it.
    pub fn read_reply(
        mut self,
        message: &AttachMessage,
    ) -> Result<(DeviceReply, MachineAnswering), AttachError> {
        let reply = helpers::read(&mut self.0, message)?;
        let transport = self
            .0
            .into_transport_mode()
            .map_err(|_| AttachError::Malformed)?;
        Ok((reply, MachineAnswering(Box::new(transport))))
    }
}

impl MachineAnswering {
    /// Message 3, which says whether the machine's user typed yes.
    pub fn answer(mut self, accept: bool) -> AttachMessage {
        let json =
            serde_json::to_vec(&MachineAnswer { accept }).expect("Serializes");
        let mut sealed = vec![0u8; json.len() + noise::TAG_LEN];
        let len = self
            .0
            .write_message(&json, &mut sealed)
            .expect("The buffer fits the message");
        sealed.truncate(len);
        AttachMessage(sealed)
    }
}

impl DeviceAttach {
    /// Reads message 1 of `secret`'s flow: the machine's hello.
    pub fn read_hello<R: Crng>(
        rng: &mut R,
        secret: &AttachSecret,
        message: &AttachMessage,
    ) -> Result<(Self, MachineHello), AttachError> {
        let mut handshake = helpers::handshake(rng, secret, false);
        let hello = helpers::read(&mut handshake, message)?;
        Ok((Self(Box::new(handshake)), hello))
    }

    /// Message 2, which carries `reply`, and the end that reads the answer.
    pub fn reply(
        mut self,
        reply: &DeviceReply,
    ) -> Result<(DeviceAwaiting, AttachMessage), AttachError> {
        let message = helpers::write(&mut self.0, reply)?;
        let transport = self
            .0
            .into_transport_mode()
            .map_err(|_| AttachError::Malformed)?;
        Ok((DeviceAwaiting(Box::new(transport)), message))
    }
}

impl DeviceAwaiting {
    /// Reads message 3: the machine's answer.
    pub fn read_answer(
        mut self,
        message: &AttachMessage,
    ) -> Result<MachineAnswer, AttachError> {
        helpers::read_transport(&mut self.0, message)
    }
}

mod helpers {
    use super::*;

    const PROLOGUE: &[u8] = b"lexe.bot/attach/v1";

    /// The handshake of `secret`'s flow, as the machine, which initiates,
    /// or the device.
    pub(super) fn handshake<R: Crng>(
        rng: &mut R,
        secret: &AttachSecret,
        machine: bool,
    ) -> HandshakeState {
        let psk = secret.derive_psk();
        noise::with_psk(rng, psk.expose_secret(), PROLOGUE, machine)
    }

    /// The handshake's next message, which carries `payload` as JSON.
    pub(super) fn write(
        handshake: &mut HandshakeState,
        payload: &impl Serialize,
    ) -> Result<AttachMessage, AttachError> {
        // Message 2's JSON holds secrets, so no copy of it outlives the call.
        let mut json =
            Zeroizing::new(Vec::with_capacity(AttachMessage::MAX_LEN));
        serde_json::to_writer(&mut *json, payload).expect("Serializes");
        let mut message = vec![0u8; AttachMessage::MAX_LEN];
        let len = handshake
            .write_message(&json, &mut message)
            .map_err(|_| AttachError::TooLong)?;
        message.truncate(len);
        Ok(AttachMessage(message))
    }

    /// The payload of the handshake's next message, `message`.
    pub(super) fn read<T: DeserializeOwned>(
        handshake: &mut HandshakeState,
        message: &AttachMessage,
    ) -> Result<T, AttachError> {
        let sealed = message.as_bytes();
        if sealed.len() > AttachMessage::MAX_LEN {
            return Err(AttachError::TooLong);
        }
        let mut json = Zeroizing::new(vec![0u8; sealed.len()]);
        let len = handshake
            .read_message(sealed, &mut json)
            .map_err(|_| AttachError::Decrypt)?;
        serde_json::from_slice(&json[..len]).map_err(|_| AttachError::Malformed)
    }

    /// The payload of a transport message, `message`.
    pub(super) fn read_transport<T: DeserializeOwned>(
        transport: &mut TransportState,
        message: &AttachMessage,
    ) -> Result<T, AttachError> {
        let sealed = message.as_bytes();
        if sealed.len() > AttachMessage::MAX_LEN {
            return Err(AttachError::TooLong);
        }
        let mut json = vec![0u8; sealed.len()];
        let len = transport
            .read_message(sealed, &mut json)
            .map_err(|_| AttachError::Decrypt)?;
        serde_json::from_slice(&json[..len]).map_err(|_| AttachError::Malformed)
    }
}

#[cfg(test)]
mod test {
    use lexe_byte_array::ByteArray;
    use lexe_crypto::rng::FastRng;
    use secrecy::Secret;

    use super::*;

    fn hello() -> MachineHello {
        MachineHello {
            home: HomeId::from_array([1; 16]),
            home_pk: *ed25519::KeyPair::from_seed(&[2; 32]).public_key(),
            keys: false,
            name: "Max's MacBook".to_owned(),
        }
    }

    fn reply() -> DeviceReply {
        DeviceReply {
            account: AccountNumber::new(8029807394).unwrap(),
            account_pk: *ed25519::KeyPair::from_seed(&[3; 32]).public_key(),
            agent_secret: Some(agent_secret()),
            device_pk: *ed25519::KeyPair::from_seed(&[5; 32]).public_key(),
            keys: None,
        }
    }

    fn agent_secret() -> AgentSecret {
        AgentSecret::new(Secret::new([4; 32]))
    }

    /// The machine and the device, each with its copy of `K`.
    fn secrets(rng: &mut FastRng) -> (AttachSecret, AttachSecret) {
        let k = AttachSecret::from_rng(rng);
        let link = k.link("https://lexe.bot");
        let copy = AttachSecret::from_link(link.expose_secret()).unwrap();
        (k, copy)
    }

    #[test]
    fn a_machine_and_a_device_with_one_link_attach() {
        let mut rng = FastRng::from_u64(1);
        let (k, copy) = secrets(&mut rng);
        let (machine, one) =
            MachineAttach::start(&mut rng, &k, &hello()).unwrap();
        let (device, read) =
            DeviceAttach::read_hello(&mut rng, &copy, &one).unwrap();
        assert_eq!(read, hello());

        let (awaiting, two) = device.reply(&reply()).unwrap();
        let (replied, answering) = machine.read_reply(&two).unwrap();
        assert_eq!(replied.account, reply().account);
        assert_eq!(replied.account_pk, reply().account_pk);
        assert_eq!(replied.device_pk, reply().device_pk);
        let replied_secret = replied.agent_secret.unwrap();
        assert_eq!(
            replied_secret.expose_secret(),
            agent_secret().expose_secret(),
        );
        assert!(replied.keys.is_none());

        let three = answering.answer(true);
        let answer = awaiting.read_answer(&three).unwrap();
        assert_eq!(answer, MachineAnswer { accept: true });

        // Each fits the mailbox with room for the longest name.
        for message in [&one, &two, &three] {
            assert!(message.as_bytes().len() < AttachMessage::MAX_LEN / 2);
        }
    }

    /// The backend, without `K`, can neither read message 1 nor answer it
    /// with a message 2 the machine takes; nor can a device with another
    /// link read it.
    #[test]
    fn nothing_without_the_link_opens_or_answers() {
        let mut rng = FastRng::from_u64(2);
        let (k, _) = secrets(&mut rng);
        let (other, _) = secrets(&mut rng);
        let (machine, one) =
            MachineAttach::start(&mut rng, &k, &hello()).unwrap();
        let read = DeviceAttach::read_hello(&mut rng, &other, &one);
        assert_eq!(read.err(), Some(AttachError::Decrypt));
        // A name shows nowhere in the bytes.
        let bytes = one.as_bytes();
        assert!(!bytes.windows(4).any(|w| w == b"Max'"));

        // A device that knows another link answers a message 1 of its own.
        let (_, theirs) =
            MachineAttach::start(&mut rng, &other, &hello()).unwrap();
        let (device, _) =
            DeviceAttach::read_hello(&mut rng, &other, &theirs).unwrap();
        let (_, two) = device.reply(&reply()).unwrap();
        let read = machine.read_reply(&two);
        assert_eq!(read.err(), Some(AttachError::Decrypt));
    }

    #[test]
    fn a_changed_or_long_message_is_refused() {
        let mut rng = FastRng::from_u64(3);
        let (k, copy) = secrets(&mut rng);
        let (machine, one) =
            MachineAttach::start(&mut rng, &k, &hello()).unwrap();
        let (device, _) =
            DeviceAttach::read_hello(&mut rng, &copy, &one).unwrap();
        let (awaiting, two) = device.reply(&reply()).unwrap();
        let mut changed = two.as_bytes().to_vec();
        *changed.last_mut().unwrap() ^= 1;
        let read = machine.read_reply(&AttachMessage::new(changed));
        assert_eq!(read.err(), Some(AttachError::Decrypt));

        let long = AttachMessage::new(vec![0; AttachMessage::MAX_LEN + 1]);
        assert_eq!(awaiting.read_answer(&long), Err(AttachError::TooLong));

        // Too long a name to send.
        let long_name = MachineHello {
            name: "x".repeat(AttachMessage::MAX_LEN),
            ..hello()
        };
        let started = MachineAttach::start(&mut rng, &k, &long_name);
        assert_eq!(started.err(), Some(AttachError::TooLong));
    }

    /// A hello from a machine before `keys` reads as one that takes `A`.
    #[test]
    fn a_hello_says_whether_its_machine_takes_keys() {
        let mut json = serde_json::to_value(hello()).unwrap();
        assert_eq!(json["keys"], false);
        json.as_object_mut().unwrap().remove("keys");
        let older = serde_json::from_value::<MachineHello>(json.clone());
        assert_eq!(older.unwrap(), hello());

        json["keys"] = true.into();
        let read = serde_json::from_value::<MachineHello>(json).unwrap();
        assert_eq!(
            read,
            MachineHello {
                keys: true,
                ..hello()
            }
        );
    }

    /// A reply with `A` alone, as every device before `keys` sent and a
    /// machine before it reads, and one with the machine's keys alone,
    /// both read.
    #[test]
    fn a_reply_reads_with_either_secret() {
        let json = serde_json::to_value(reply()).unwrap();
        let fields = json.as_object().unwrap().keys().collect::<Vec<_>>();
        assert_eq!(
            fields,
            ["account", "account_pk", "agent_secret", "device_pk"]
        );
        let read = serde_json::from_value::<DeviceReply>(json).unwrap();
        let secret = read.agent_secret.unwrap();
        assert_eq!(secret.expose_secret(), agent_secret().expose_secret());
        assert!(read.keys.is_none());

        let home = hello().home;
        let with_keys = DeviceReply {
            agent_secret: None,
            keys: Some(agent_secret().derive_machine_keys(&home)),
            ..reply()
        };
        let json = serde_json::to_value(&with_keys).unwrap();
        let fields = json.as_object().unwrap().keys().collect::<Vec<_>>();
        assert_eq!(fields, ["account", "account_pk", "device_pk", "keys"]);
        let read = serde_json::from_value::<DeviceReply>(json).unwrap();
        assert!(read.agent_secret.is_none());
        let psk = agent_secret().derive_session_psk(&home);
        let read_psk = read.keys.unwrap().session_psk;
        assert_eq!(read_psk.expose_secret(), psk.expose_secret());
    }

    #[test]
    fn names_show_cleaned_and_cut() {
        let named = |name: &str| MachineHello {
            name: name.to_owned(),
            ..hello()
        };
        let shown = named(" Max's\n\u{202e}MacBook ").shown_name();
        assert_eq!(shown.as_deref(), Some("Max's MacBook"));
        let long = named(&"é".repeat(80)).shown_name().unwrap();
        assert_eq!(long.chars().count(), MachineHello::MAX_NAME_CHARS);
        assert_eq!(named("\u{7}  ").shown_name(), None);
    }

    /// No `Debug` shows a secret, a flow's id or a message's bytes.
    #[test]
    fn debug_shows_no_secret() {
        let flow = AttachFlow::new([0xab; 32]);
        assert_eq!(format!("{flow:?}"), "AttachFlow(..)");
        let message = AttachMessage::new(vec![0xab; 3]);
        assert_eq!(format!("{message:?}"), "AttachMessage(3 bytes)");
        let keys = agent_secret().derive_machine_keys(&hello().home);
        let both = DeviceReply {
            keys: Some(keys),
            ..reply()
        };
        let shown = format!("{both:?}");
        assert!(shown.contains("AgentSecret(..)"), "{shown}");
        assert!(shown.contains("LogKey(..)"), "{shown}");
        assert!(!shown.contains("0404"), "{shown}");
    }
}
