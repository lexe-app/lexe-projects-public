//! Types shared by every part of lexe.bot: `lexebot`, the clients and the
//! backend. No I/O and no async runtime, so that it builds for wasm32.
//!
//! - [`api`]: the backend's HTTP API models and its signed requests.
//! - [`attach`]: adding a machine to the account from a signed-in device.
//! - [`browser`]: the agent's browser, as the clients show it: the hand-over,
//!   and a call waiting for the user.
//! - [`copy`]: the copies a device keeps of a cloud home's files, sealed.
//! - [`deploy`]: each deployment's origins and release keys.
//! - [`enclave`]: what a home's checkers verified of the enclaves it calls, and
//!   who can read a chat.
//! - [`feedback`]: what a person writes Lexe, sealed to Lexe's feedback key.
//! - [`folders`]: the command that shares a folder of the user's computer.
//! - [`ghost`]: a bot's ghost, the color and the shape it is drawn as.
//! - [`ids`]: identifiers for accounts, homes, chats, nodes, writers, routines,
//!   connections and blobs.
//! - [`keys`]: the password, the seeds, every key derived from them, and a
//!   home's key.
//! - [`log`]: the signed records of an account's log, and the model they build.
//! - [`mark`]: how far a cloud home read the log, signed for its computer.
//! - [`message`]: the quotes and lists of a message that a person typed.
//! - [`offer`]: why the agent offers to connect, as its card shows it.
//! - [`outside`]: the models outside a TEE that a cloud home may call.
//! - [`question`]: a question the agent asks the user with answers to choose
//!   from.
//! - [`release`]: which release of `lexebot` a build is, and the signed
//!   manifest of each deployment's latest.
//! - [`seal`]: sealing records and blobs under the log key.
//! - [`secret`]: the rules of the user's secrets that a cloud home keeps.
//! - [`session`]: the end-to-end encrypted agent session between a client and a
//!   home, and pairing.
//! - [`share`]: encrypted document copies and their reader links.
//! - [`skills`]: the names of the agent's built-in skills.
//! - [`text`]: the characters that can make a label read as other than it is.
//! - [`vault`]: the secrets of a home's connections and the user's, sealed for
//!   the backend.
//! - [`version`]: lexe.bot's version, and what each of its programs says it is.

// The account detail's JSON snapshot nests deeper than `json!` may by default.
#![cfg_attr(test, recursion_limit = "256")]

pub mod api;
pub mod attach;
pub mod browser;
pub mod copy;
pub mod deploy;
pub mod enclave;
pub mod feedback;
pub mod folders;
pub mod ghost;
pub mod ids;
pub mod keys;
pub mod log;
pub mod mark;
pub mod message;
pub mod offer;
pub mod order;
pub mod outside;
pub mod pictures;
pub mod places;
pub mod products;
pub mod question;
pub mod release;
pub mod seal;
pub mod secret;
pub mod session;
pub mod share;
pub mod skills;
pub mod text;
pub mod vault;
pub mod version;
