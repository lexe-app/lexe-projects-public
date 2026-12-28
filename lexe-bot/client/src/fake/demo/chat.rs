//! Map a single recorded conversation onto its already seeded chat.

use super::*;
use crate::tape::{Role, TapedBody};

pub(super) struct Chat {
    id: ChatId,
    home: HomeId,
    requests: BTreeMap<RecordRef, RecordRef>,
    created: bool,
    run: Option<Run>,
}

/// Reject dangling references before writing any part of a turn.
pub(super) fn valid(entries: &[Entry]) -> bool {
    let mut requests = BTreeSet::new();
    let mut turns = BTreeSet::new();
    let mut nodes = BTreeSet::new();
    let mut head = None;
    for entry in entries {
        let Event::Body(TapedBody { role, id, body }) = &entry.record else {
            continue;
        };
        let known = |re: RecordRef| requests.contains(&re);
        let ok = match body {
            Body::Request {
                request,
                run: None,
                trial: None,
                ..
            } => {
                let ok = match request {
                    Request::NewChat { attachments, .. } =>
                        requests.is_empty() && attachments.is_empty(),
                    Request::Send {
                        attachments,
                        after_stop,
                        ..
                    } => after_stop.is_none_or(known) && attachments.is_empty(),
                    Request::Edit { attachments, .. } => attachments.is_empty(),
                    Request::Approve { .. }
                    | Request::SetHead { .. }
                    | Request::Regenerate { .. }
                    | Request::Rename { .. }
                    | Request::SetEffort { .. }
                    | Request::SetModel { .. } => true,
                    _ => false,
                };
                if request.is_turn() {
                    turns.insert(*id);
                }
                ok && *role == Role::Device && requests.insert(*id)
            }
            _ if *role != Role::Home => false,
            Body::Node(node) => {
                let user = match &node.payload {
                    Payload::User {
                        from, attachments, ..
                    } => from.is_none_or(known) && attachments.is_empty(),
                    _ => true,
                };
                let parent = head == node.parent;
                head = Some(node.id);
                user && parent
                    && nodes.insert(node.id)
                    && node.re.is_none_or(known)
            }
            Body::Head {
                head: moved, re, ..
            } => {
                head = *moved;
                moved.is_none_or(|id| nodes.contains(&id))
                    && re.is_none_or(known)
            }
            Body::Chat { re, .. } => re.is_none_or(known),
            Body::Ack { re, .. } => {
                turns.remove(re);
                known(*re)
            }
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    !requests.is_empty() && turns.is_empty()
}

impl Chat {
    pub(super) fn new(home: HomeId, id: ChatId) -> Self {
        Self {
            id,
            home,
            requests: BTreeMap::new(),
            created: false,
            run: None,
        }
    }

    pub(super) fn advance(
        &mut self,
        ctx: &Ctx,
        entries: &mut VecDeque<Entry>,
        at: u32,
        skipping: bool,
    ) -> Result<(), End> {
        let mut growing = Vec::<(NodeId, DeltaField, String)>::new();
        while let Some(entry) = entries.pop_front_if(|e| e.at_ms <= at) {
            match entry.record {
                Event::Body(taped) => {
                    if let Body::Node(node) = &taped.body {
                        growing.retain(|(id, ..)| *id != node.id);
                    }
                    self.body(ctx, taped)?;
                }
                Event::Message(ToClient::Delta {
                    item, field, text, ..
                }) =>
                    if !skipping {
                        let _ = ctx.stream_piece(
                            self.home, self.id, item, field, &text,
                        );
                    } else if let Some((_, _, so_far)) = growing
                        .iter_mut()
                        .find(|(id, f, _)| *id == item && *f == field)
                    {
                        so_far.push_str(&text);
                    } else {
                        growing.push((item, field, text));
                    },
                Event::Message(ToClient::Run(mut run)) => {
                    run.chat = self.id;
                    self.run = Some(run.clone());
                    let mut world = ctx.lock();
                    world.home(self.home).runs.insert(self.id, run.state);
                    ctx.send(&mut world, self.home, ToClient::Run(run));
                }
                Event::Message(ToClient::Item { node, .. }) => {
                    // Item finishes only the text the client has received.
                    for (id, field, text) in
                        growing.extract_if(.., |(id, ..)| *id == node)
                    {
                        let _ = ctx
                            .stream_piece(self.home, self.id, id, field, &text);
                    }
                    ctx.send(
                        &mut ctx.lock(),
                        self.home,
                        ToClient::Item {
                            chat: self.id,
                            node,
                        },
                    );
                }
                _ => (),
            }
        }
        for (id, field, text) in growing {
            let _ = ctx.stream_piece(self.home, self.id, id, field, &text);
        }
        // The recorder stops at the last ack, before the following idle
        // message.
        if entries.is_empty()
            && self
                .run
                .take()
                .is_some_and(|run| run.state != RunState::Idle)
        {
            ctx.run(self.home, self.id, RunState::Idle);
        }
        Ok(())
    }

    fn body(&mut self, ctx: &Ctx, taped: TapedBody) -> Result<(), End> {
        let home = self.home;
        let chat = self.id;
        let mapped = |re: RecordRef| self.requests[&re];
        let body = match taped.body {
            Body::Request { request, .. } => {
                let request = match request {
                    Request::NewChat {
                        text,
                        attachments,
                        tz,
                        ..
                    } => Request::Send {
                        text,
                        attachments,
                        tz,
                        after_stop: None,
                        continues: false,
                    },
                    Request::Send {
                        text,
                        attachments,
                        tz,
                        after_stop,
                        continues,
                    } => Request::Send {
                        text,
                        attachments,
                        tz,
                        after_stop: after_stop.map(mapped),
                        continues,
                    },
                    other => other,
                };
                let body = Body::Request {
                    home,
                    chat: Some(chat),
                    request,
                    run: None,
                    trial: None,
                };
                let re = ctx.demo_upload(Some(body)).ok_or(End::Closed)?;
                self.requests.insert(taped.id, re);
                return Ok(());
            }
            Body::Chat {
                title,
                model,
                effort,
                level,
                re,
                ..
            } => {
                if !self.created {
                    self.created = true;
                    return Ok(());
                }
                Body::Chat {
                    chat,
                    home,
                    title,
                    model,
                    effort,
                    level,
                    re: re.map(mapped),
                }
            }
            Body::Head { head, re, .. } => Body::Head {
                chat,
                head,
                re: re.map(mapped),
            },
            Body::Node(mut node) => {
                node.chat = chat;
                node.at = ctx.platform.now_ms();
                node.re = node.re.map(mapped);
                if let Payload::User { from, author, .. } = &mut node.payload {
                    *from = from.map(mapped);
                    *author = from.map_or(home.into(), |re| re.writer);
                }
                ctx.lock().home(home).streamed.remove(&node.id);
                Body::Node(node)
            }
            Body::Ack { re, outcome, cut } => Body::Ack {
                re: mapped(re),
                outcome,
                cut,
            },
            _ => return Err(End::Failed),
        };
        ctx.write(home, body);
        Ok(())
    }

    pub(super) fn pulse(&self, ctx: &Ctx) {
        if let Some(run) = &self.run
            && run.state == RunState::Thinking
        {
            ctx.send(&mut ctx.lock(), self.home, ToClient::Run(run.clone()));
        }
    }
}

impl Ctx {
    /// Allocate the device's real next number. A read receipt or a message
    /// already in its outbox must land before the tape's request.
    pub(in crate::fake) fn demo_upload(
        &self,
        body: Option<Body>,
    ) -> Option<RecordRef> {
        let mut world = self.lock();
        let client = self.client.upgrade()?;
        let (re, records) = client.update_unseen(|account| {
            let state = &mut account.state;
            let re = body
                .and_then(|body| {
                    state
                        .write(self.platform.now_ms(), body, &account.keys)
                        .ok()
                })
                .map(|r| r.as_ref());
            let records = state
                .outbox
                .iter()
                .map(|o| o.record.clone())
                .collect::<Vec<_>>();
            (re, records)
        })?;
        for record in records {
            self.append(&mut world, record);
        }
        re
    }
}
