//! The account's policy for model requests on homes that advertise it.

use std::collections::BTreeSet;

use lexe_bot_agent::{
    harness::HarnessError,
    provider::{Message, ProviderError, Request},
};
use lexe_bot_core::{
    enclave::PrivacyLevel,
    ids::ModelId,
    log::{Outcome, model::Model},
    session::IncognitoPrivacy,
};

use crate::outside::Refused;

pub const TEE_ONLY: &str = "This account sends chats to TEE models only. \
                            This chat's model or route is outside a TEE.";
pub const MEMORY_OFF: &str = "Shared memory isn't available to this model.";
const REDACTED: &str = "[Shared memory was withheld.]";
const REDACTED_ARGS: &str = "{}";
const MEMORY_OPEN: &str = "\n\n<memory>\n";
const MEMORY_CLOSE: &str = "\n</memory>";

pub fn authorize(
    model: &Model,
    level: PrivacyLevel,
) -> Result<(), &'static str> {
    if model.privacy().tee_only && level != PrivacyLevel::Tee {
        return Err(TEE_ONLY);
    }
    Ok(())
}

pub(crate) fn incognito(
    account: &Model,
    level: PrivacyLevel,
    confirmed: IncognitoPrivacy,
) -> Result<(), &'static str> {
    authorize(account, level)?;
    let policy = account.privacy();
    if confirmed.level != level
        || confirmed.revision != IncognitoPrivacy::revision(policy.revision)
        || (level != PrivacyLevel::Tee
            && policy.warn_on_switch
            && !confirmed.confirmed)
    {
        return Err("Confirm the incognito model and privacy settings again.");
    }
    Ok(())
}

pub fn allows_memory(model: &Model, level: PrivacyLevel) -> bool {
    level == PrivacyLevel::Tee || model.non_tee_memory_allowed()
}

pub fn provider_failure(why: &str) -> ProviderError {
    ProviderError::Failed(Some(why.to_owned()))
}

pub fn refusal(error: &HarnessError) -> Option<Outcome> {
    let HarnessError::Provider(message) = error else {
        return None;
    };
    let why = [MEMORY_OFF]
        .into_iter()
        .chain(Refused::WORDS)
        .find(|why| *message == provider_failure(why).to_string())?;
    Some(Outcome::Failed {
        message: why.to_owned(),
    })
}

tokio::task_local! {
    /// A live turn keeps its route choice even if the chat's choice changes.
    pub static TURN_MODEL: ModelId;
}

pub fn withhold_tool(name: &str) -> Option<&'static str> {
    memory_tool(name).then_some(REDACTED)
}

fn memory_tool(name: &str) -> bool {
    matches!(
        name,
        "remember"
            | "change_memory"
            | "bump_memory"
            | "forget_memory"
            | "edit_memory"
    )
}

pub fn contains_memory(request: &Request) -> bool {
    request.messages.iter().any(|message| match message {
        Message::System { text } => text.contains(MEMORY_OPEN),
        Message::Assistant { calls, .. } =>
            calls.iter().any(|call| memory_tool(&call.name)),
        _ => false,
    })
}

/// Omits managed memory from the outgoing copy of a request. The chat's
/// own prose, including earlier answers, is still its history.
pub fn redact(request: &mut Request) {
    let mut memory_calls = BTreeSet::new();
    for message in &mut request.messages {
        match message {
            Message::System { text } => {
                while let Some(start) = text.find(MEMORY_OPEN) {
                    let body = start + MEMORY_OPEN.len();
                    let end = text[body..]
                        .find(MEMORY_CLOSE)
                        .map_or(text.len(), |end| {
                            body + end + MEMORY_CLOSE.len()
                        });
                    text.replace_range(start..end, "");
                }
            }
            Message::Assistant { calls, .. } => {
                for call in
                    calls.iter_mut().filter(|call| memory_tool(&call.name))
                {
                    memory_calls.insert(call.id.clone());
                    call.arguments = REDACTED_ARGS.to_owned();
                }
            }
            Message::Tool { call, text } if memory_calls.remove(call) => {
                *text = REDACTED.to_owned();
            }
            _ => (),
        }
    }
}
