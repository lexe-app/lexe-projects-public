//! What an unlocked account derives from its seed, and the device's own
//! identity.

use lexe_bot_core::{
    copy::CopyKey,
    ids::WriterId,
    keys::{AgentSecret, BotSeed},
    log::{Gate, Node, Payload, Request},
    seal::LogKey,
};
use lexe_cloud_core::keys::RootSecret;
use lexe_crypto::{
    ed25519,
    rng::{Crng, RngExt},
};
use secrecy::{ExposeSecret, Secret};
use serde::{Deserialize, Serialize};

use crate::view::{ErrorKind, ErrorView};

/// The account's keys, while it is unlocked.
pub(crate) struct Keys {
    pub seed: BotSeed,
    /// Signs to lexe.bot's backend, the log's records and approvals.
    pub account: ed25519::KeyPair,
    /// lexe.cloud's root secret, which makes the account a lexe.cloud user.
    pub root: RootSecret,
    /// What a home is given.
    pub agent: AgentSecret,
    /// Seals the log's records and blobs.
    pub log: LogKey,
    /// Seals this device's copies of the homes' files.
    pub copies: CopyKey,
}

impl Keys {
    /// Signs the answer `allow` to tool call `node`, if its gate asks for a
    /// signature.
    pub fn sign_approval(
        &self,
        node: &Node,
        allow: bool,
    ) -> Result<Option<ed25519::Signature>, ErrorView> {
        let Payload::ToolCall {
            name, input, gate, ..
        } = &node.payload
        else {
            let error = "That isn't a tool call";
            return Err(ErrorView::new(ErrorKind::Other, error));
        };
        Ok((*gate == Some(Gate::SignedApproval)).then(|| {
            let message =
                Request::approval_message(&node.id, allow, name, input);
            self.account.sign_raw(&message)
        }))
    }
}

/// This install of the client: the writer it is in the log, and the key it
/// signs its sessions and its records with, which a machine home pairs with.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Device {
    pub writer: WriterId,
    #[serde(with = "lexe_serde::hexstr_or_bytes")]
    key: [u8; 32],
}

impl Keys {
    pub fn new(seed: BotSeed) -> Self {
        let root = seed.derive_root_secret();
        let agent = AgentSecret::from_host_secret(&root.derive_host_secret());
        Self {
            account: seed.derive_account_key_pair(),
            root,
            log: agent.derive_log_key(),
            copies: CopyKey::derive(&seed),
            agent,
            seed,
        }
    }

    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self::new(BotSeed::from_rng(rng))
    }

    /// The seed's bytes, to keep where the platform keeps secrets.
    pub fn seed_bytes(&self) -> &[u8; 32] {
        self.seed.expose_secret()
    }

    pub fn from_seed_bytes(bytes: [u8; 32]) -> Self {
        Self::new(BotSeed::new(Secret::new(bytes)))
    }
}

impl Device {
    pub fn from_rng<R: Crng>(rng: &mut R) -> Self {
        Self {
            writer: WriterId::from_rng(rng),
            key: rng.gen_bytes(),
        }
    }

    /// `writer`, with a key that is the same each time.
    #[cfg(any(test, feature = "fake"))]
    pub fn with_writer(writer: WriterId) -> Self {
        let key = [0xde; 32];
        Self { writer, key }
    }

    pub fn key_pair(&self) -> ed25519::KeyPair {
        ed25519::KeyPair::from_seed(&self.key)
    }
}
