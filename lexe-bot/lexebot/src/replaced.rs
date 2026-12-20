//! The `<replaced>` section, which tells a turn's model what the versions of
//! its chat off its path did. An edit, a regeneration, a step back or another
//! version chosen leaves nodes off the path, which the model never reads,
//! while what their tool calls did to the computer stays.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet},
};

use lexe_bot_core::{
    ids::ChatId,
    log::{Node, Payload, model::Model},
};

/// The most tool names the section lists.
const MAX_NAMES: usize = 8;

/// The section for a turn of `chat` from `path`, if the chat's nodes off it
/// hold tool calls: how many, and their tools, most used first.
pub fn section(model: &Model, chat: ChatId, path: &[Node]) -> Option<String> {
    let on_path = path.iter().map(|node| node.id).collect::<BTreeSet<_>>();
    let nodes = model.chat(&chat).map(|chat| chat.nodes.as_slice());
    let mut uses = BTreeMap::<&str, usize>::new();
    for id in nodes.unwrap_or_default() {
        let payload = model.node(id).map(|entry| &entry.node.payload);
        if let Some(Payload::ToolCall { name, .. }) = payload
            && !on_path.contains(id)
        {
            *uses.entry(name).or_default() += 1;
        }
    }
    let calls = match uses.values().sum::<usize>() {
        0 => return None,
        1 => "1 tool call".to_owned(),
        n => format!("{n} tool calls"),
    };

    // Most used first: the sort is stable, so ties stay in name order.
    let mut names = uses.into_iter().collect::<Vec<_>>();
    names.sort_by_key(|(_, uses)| Reverse(*uses));
    let mut tools = names
        .iter()
        .take(MAX_NAMES)
        .map(|(name, _)| *name)
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > MAX_NAMES {
        tools.push_str(" and others");
    }

    Some(format!(
        "Parts of this chat that you can't see were replaced: the user \
         edited a message, regenerated a reply, went back or chose another \
         version. In them you made {calls} ({tools}). The computer, its \
         browser tabs and its files are as those calls left them, and \
         anything sent stays sent. Check the state before you rely on it, \
         and ask before you repeat something that may already be done."
    ))
}
