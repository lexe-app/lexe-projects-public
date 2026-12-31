//! The subset of connection tools advertised on an inference request.

use std::{collections::HashSet, mem, sync::Arc};

use lexe_bot_agent::{
    provider::{Message, Request},
    tools,
};
use lexe_bot_core::log::{ConnectionState, Grant};
use serde_json::{Value, json};

use super::{
    ConnectionSource, NO_CREDENTIALS, NO_PROVIDER, OfferConnection, REPAIR,
    RegisteredTool, THROUGH_TOOLS,
};
use crate::untrusted;

const OFFER_DISCOVERY: &str = "Offer access to the user's mail, calendars or \
    cloud files. If a task or capability question needs access that is \
    missing, including when its tools are absent, briefly explain why and \
    call offer_connection with the matching kind.";

const CONNECTION_RULE: &str = "Use the connection tools for mail, calendars \
    and cloud files at providers they support. Never reach those services \
    through a browser or other computer tools. If a task or capability \
    question needs access that is missing, including when a family's tools \
    are absent, briefly explain why and call offer_connection right away \
    with mail, calendar or files. The turn ends at the card, which asks for \
    approval. The provider handles sign-in. If declined, offer again only \
    if asked.";

pub(crate) struct Declarations {
    source: Arc<dyn ConnectionSource>,
    entries: Vec<Entry>,
    offer_description: String,
}

struct Entry {
    name: String,
    grant: Option<Grant>,
    /// Absent when the tool needs a computer this home lacks.
    declaration: Option<Value>,
    summary: Option<String>,
}

impl Declarations {
    pub(crate) fn new(
        source: Arc<dyn ConnectionSource>,
        registered: &[RegisteredTool],
        has_computer: bool,
    ) -> Self {
        let entries = registered
            .iter()
            .map(|RegisteredTool { grant, tool }| {
                let name = tool.name().to_owned();
                let available =
                    (has_computer || !tool.needs_computer()) && tool.declared();
                let declaration =
                    available.then(|| tools::declaration(&**tool));
                let summary = tool
                    .snippet()
                    .map(|snippet| format!("- {name}: {snippet}"));
                Entry {
                    name,
                    grant: *grant,
                    declaration,
                    summary,
                }
            })
            .collect();

        let old = OfferConnection::DESCRIPTION;
        let (_, card) = old
            .split_once("The user sees a card:")
            .expect("Offer describes the card");
        let offer_description =
            format!("{OFFER_DISCOVERY} The user sees a card:{card}");
        Self {
            source,
            entries,
            offer_description,
        }
    }

    pub(crate) fn apply(&self, request: &mut Request) {
        if request.tools.is_empty() {
            return;
        }
        let Some(Message::System { text }) = request.messages.first_mut()
        else {
            return;
        };
        let Some((before, rest)) = text.split_once("\n<tools>\n") else {
            return;
        };
        let Some((index, after)) = rest.split_once("\n</tools>") else {
            return;
        };
        let grants = self.grants();

        let listed = self.select(
            index.lines().map(str::to_owned),
            |line| {
                line.strip_prefix("- ")?
                    .split_once(": ")
                    .map(|(name, _)| name)
            },
            |entry| entry.summary.clone(),
            &grants,
        );
        let updated = connection_rules(after);
        let listed = listed.join("\n");
        *text = format!("{before}\n<tools>\n{listed}\n</tools>{updated}");

        request.tools = self.select(
            mem::take(&mut request.tools),
            |tool| tool["function"]["name"].as_str(),
            |entry| entry.declaration.clone(),
            &grants,
        );
        if let Some(offer) = request
            .tools
            .iter_mut()
            .find(|tool| tool["function"]["name"] == OfferConnection::NAME)
        {
            offer["function"]["description"] = json!(self.offer_description);
        }
    }

    fn grants(&self) -> HashSet<Grant> {
        let providers = self.source.providers();
        self.source
            .connections()
            .into_iter()
            .filter(|connection| {
                connection.state == ConnectionState::Connected
                    && providers.contains(&connection.provider)
            })
            .flat_map(|connection| connection.grants)
            .collect()
    }

    /// Keep a pin's entries where present. Restore missing entries from the
    /// registry in order, at the pin's first connection tool.
    fn select<T>(
        &self,
        old: impl IntoIterator<Item = T>,
        name: impl Fn(&T) -> Option<&str>,
        fallback: impl Fn(&Entry) -> Option<T>,
        grants: &HashSet<Grant>,
    ) -> Vec<T> {
        let mut pinned =
            (0..self.entries.len()).map(|_| None).collect::<Vec<_>>();
        let mut others = Vec::new();
        let mut at = None;
        for value in old {
            let slot = name(&value).and_then(|name| {
                self.entries.iter().position(|entry| entry.name == name)
            });
            match slot {
                Some(slot) => {
                    at.get_or_insert(others.len());
                    pinned[slot] = Some(value);
                }
                None => others.push(value),
            }
        }
        let kept =
            self.entries
                .iter()
                .zip(pinned)
                .filter_map(|(entry, pinned)| {
                    entry.declaration.as_ref()?;
                    if entry.grant.is_some_and(|grant| !grants.contains(&grant))
                    {
                        return None;
                    }
                    pinned.or_else(|| fallback(entry))
                });
        let at = at.unwrap_or(0);
        others.splice(at..at, kept);
        others
    }
}

fn connection_rules(after: &str) -> String {
    let Some((before, rest)) = after.split_once("\n<rules>\n") else {
        return after.to_owned();
    };
    let Some((rules, tail)) = rest.split_once("\n</rules>") else {
        return after.to_owned();
    };
    let mut rules = rules
        .lines()
        .map(|line| {
            if line.strip_prefix("- ") == Some(THROUGH_TOOLS) {
                format!("- {CONNECTION_RULE}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>();
    for rule in [
        CONNECTION_RULE,
        NO_PROVIDER,
        NO_CREDENTIALS,
        REPAIR,
        untrusted::GUIDELINE,
    ] {
        let line = format!("- {rule}");
        if !rules.contains(&line) {
            rules.push(line);
        }
    }
    let rules = rules.join("\n");
    format!("{before}\n<rules>\n{rules}\n</rules>{tail}")
}
