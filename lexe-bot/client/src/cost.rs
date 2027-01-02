//! What a request has cost so far, as the client works it out from its
//! chat's log: each of its model's responses, and each other call its home
//! logged in a `usage` record, by its tokens at the model's price, and each
//! web search that the provider answered, at the offer's price. A request is
//! a message and the path's nodes after it, up to the next message.

use lexe_bot_core::{
    ids::{ChatId, NodeId},
    log::{Node, Payload, Request, model::PendingRequest},
};

use crate::{
    account::AccountState,
    credit,
    view::{CostView, TurnOutcome},
};

/// The tool whose calls the provider charges as web searches.
const WEB_SEARCH: &str = "web_search";

/// One USD micro-dollar, in the pico-dollars that
/// [`ModelPrice::cost_pico`](lexe_bot_core::api::ModelPrice::cost_pico)
/// gives.
const MICRO_PICO: u128 = 1_000_000;

/// What a request has cost so far.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Cost {
    /// Its model's responses' part, in USD micro-dollars, rounded up.
    pub model_micro: u64,
    /// Its web searches that the provider answered.
    pub searches: u32,
    /// Their part, in USD micro-dollars.
    pub search_micro: u64,
}

impl Cost {
    /// As the views show it, once it is a credit.
    pub(crate) fn view(&self) -> Option<CostView> {
        let micro = self.model_micro.saturating_add(self.search_micro);
        (micro >= credit::CREDIT_MICRO.unsigned_abs()).then(|| CostView {
            credits: credit::price_words(micro),
            searches: self.searches,
            search_credits: credit::part_words(self.search_micro),
            model_credits: credit::part_words(self.model_micro),
        })
    }
}

impl AccountState {
    /// What the request of `chat`'s message `message` cost, `rest` being
    /// the path after the message: `None` while it runs
    /// ([`Self::running_cost`]), or where [`Self::cost`] can't tell it.
    pub(crate) fn request_cost(
        &self,
        chat: ChatId,
        message: NodeId,
        rest: &[&Node],
    ) -> Option<Cost> {
        let next = rest
            .iter()
            .position(|node| matches!(node.payload, Payload::User { .. }));
        if next.is_none() && self.running_turn(&chat, message).is_some() {
            return None;
        }
        let replies = &rest[..next.unwrap_or(rest.len())];
        // The message's own calls, as its title's, are its first request's,
        // whose first reply is its first child, and not a regenerate's.
        let first = self.model.node(&message);
        let first = first.and_then(|entry| entry.children.first());
        let first_request =
            replies.first().is_none_or(|reply| Some(&reply.id) == first);
        let message = first_request.then_some(message);
        // A response its stop or failure left without usage counts as
        // nothing once that ended the request.
        let spared = |last| self.ended_early(chat, last);
        self.cost(&chat, message, replies.iter().copied(), spared)
    }

    /// What the request that `chat`'s turn runs has cost so far: the path's
    /// last, unless it is over. `None` where [`Self::cost`] can't tell it.
    pub(crate) fn running_cost(&self, chat: &ChatId) -> Option<Cost> {
        if !self.model.running(chat) {
            return None;
        }
        // The path's last request, back from its head to its message.
        let mut replies = Vec::new();
        let mut next = self.model.chat(chat)?.head;
        let message = loop {
            let entry = self.model.node(&next?)?;
            if let Payload::User { .. } = entry.node.payload {
                break entry.node.id;
            }
            replies.push(entry);
            next = entry.node.parent;
        };
        let turn = self.running_turn(chat, message)?;
        // A regenerate's replies are those written after its request, and
        // not those it replaces, nor its message's own calls.
        let replies = replies.into_iter().rev().filter(|e| e.seq > turn.seq);
        let regenerates = matches!(turn.request, Request::Regenerate { .. });
        let message = (!regenerates).then_some(message);
        // A response its stop left without usage counts as nothing until
        // the turn's end says.
        let replies = replies.map(|entry| &entry.node);
        self.cost(chat, message, replies, |_| true)
    }

    /// The open turn of `chat` whose request is message `message`'s: the
    /// one that wrote it, or a regenerate of it.
    fn running_turn(
        &self,
        chat: &ChatId,
        message: NodeId,
    ) -> Option<&PendingRequest> {
        self.model.open_turn(chat).find(|turn| match turn.request {
            Request::Regenerate { node } => node == message,
            _ => turn.user_node == Some(message),
        })
    }

    /// Whether a turn of `chat` ended early at node `last`: stopped, failed
    /// or out of credit.
    fn ended_early(&self, chat: ChatId, last: NodeId) -> bool {
        self.turn_end(chat, Some(last)).is_some_and(|end| {
            matches!(
                end.outcome,
                TurnOutcome::Stopped
                    | TurnOutcome::Failed { .. }
                    | TurnOutcome::NoCredit { .. }
            )
        })
    }

    /// What `replies` cost, the nodes of a request of `chat` after its
    /// message, in path order, with the calls that `usage` records name
    /// them for, and those they name `message` for, if given, of which one
    /// whose model has no price counts as nothing. `None` where the home
    /// isn't charged for its models, as a machine home isn't until its
    /// status says, or where the log can't tell it: a response of a model
    /// with no price, a search with none, or a response without usage,
    /// unless it is the last and `spared` says it counts as nothing.
    fn cost<'a>(
        &self,
        chat: &ChatId,
        message: Option<NodeId>,
        replies: impl IntoIterator<Item = &'a Node>,
        spared: impl FnOnce(NodeId) -> bool,
    ) -> Option<Cost> {
        let home = self.chat_home(chat)?;
        if !self.is_cloud(&home) && !self.charged_homes.contains(&home) {
            return None;
        }

        let (mut model_pico, mut searches) = (0u128, 0u32);
        let mut search_calls = Vec::new();
        // A response without usage, which only the last may be.
        let mut unmetered = None;
        let mut named = message.into_iter().collect::<Vec<_>>();
        for node in replies {
            if unmetered.is_some() {
                return None;
            }
            named.push(node.id);
            match &node.payload {
                Payload::Assistant {
                    model,
                    usage: Some(usage),
                    ..
                } => {
                    let pico = self.prices.get(model)?.cost_pico(usage);
                    model_pico = model_pico.saturating_add(pico);
                }
                Payload::Assistant { usage: None, .. } =>
                    unmetered = Some(node.id),
                Payload::ToolCall { call, name, .. } if name == WEB_SEARCH =>
                    search_calls.push(call),
                Payload::ToolResult {
                    call,
                    is_error: false,
                    ..
                } if search_calls.contains(&call) => searches += 1,
                _ => (),
            }
        }
        if unmetered.is_some_and(|last| !spared(last)) {
            return None;
        }
        // A call off the path outlives its model's place in the list, as an
        // old chat's title does, so one with no price counts as nothing.
        let calls = named.iter().flat_map(|node| self.model.usage(node));
        for (model, usage) in calls {
            if let Some(price) = self.prices.get(model) {
                let pico = price.cost_pico(usage);
                model_pico = model_pico.saturating_add(pico);
            }
        }

        let search_micro = match searches {
            0 => 0,
            _ => {
                let each = self.shown_credits()?.offer.search_micro?;
                each.saturating_mul(u64::from(searches))
            }
        };
        let model_micro = model_pico.div_ceil(MICRO_PICO);
        Some(Cost {
            model_micro: u64::try_from(model_micro).unwrap_or(u64::MAX),
            searches,
            search_micro,
        })
    }
}

#[cfg(test)]
mod test {
    use lexe_bot_core::{
        api::ModelPrice,
        enclave::{EnclaveCheck, Enclaves},
        ids::ModelId,
        log::{Body, HomeKind, Outcome, Part, RecordRef, Usage},
        session::{ComputerState, ToClient},
    };

    use super::*;
    use crate::blocks::test::{Log, asks, chat, device, home, id, started_on};

    const MODEL: &str = "glm-5.3";

    /// What each response uses: 1,000 tokens read afresh, 9,000 from the
    /// cache and 100 written, which cost 1,252.5 micro-dollars at its
    /// model's price.
    const USAGE: Usage = Usage {
        input_tokens: 10_000,
        output_tokens: 100,
        cached_tokens: 9_000,
    };

    /// A chat started on a home of `kind`, its model priced.
    fn priced(kind: HomeKind) -> Log {
        let mut log = started_on(Log::with_home(kind));
        let price = ModelPrice {
            input_micro: 900_000,
            output_micro: 2_175_000,
            cached_input_micro: Some(15_000),
        };
        log.state.prices.insert(ModelId::from(MODEL), price);
        log
    }

    /// What `responses` of [`USAGE`] cost.
    fn spent(responses: u128) -> Cost {
        let model_micro = (1_252_500_000 * responses).div_ceil(MICRO_PICO);
        Cost {
            model_micro: u64::try_from(model_micro).unwrap(),
            searches: 0,
            search_micro: 0,
        }
    }

    /// Asks for a turn, whose message the home writes as node `message`.
    fn ask(log: &mut Log, message: NodeId) -> RecordRef {
        let text = "Go on".to_owned();
        let request = Request::Send {
            text: text.clone(),
            attachments: Vec::new(),
            tz: None,
            after_stop: None,
            continues: false,
        };
        let re = log.write(device(), asks(Some(chat()), request));
        let user = Payload::User {
            text,
            attachments: Vec::new(),
            author: device(),
            from: Some(re),
            tz: None,
        };
        log.node_at(message, 0, user, None);
        re
    }

    fn respond(log: &mut Log, node: NodeId, usage: Option<Usage>) {
        let response = Payload::Assistant {
            text: "Sure".to_owned(),
            reasoning: None,
            model: ModelId::from(MODEL),
            usage,
        };
        log.node_at(node, 0, response, None);
    }

    fn search(log: &mut Log, node: NodeId, call: &str) {
        let payload = Payload::ToolCall {
            call: call.to_owned(),
            name: WEB_SEARCH.to_owned(),
            input: "{}".to_owned(),
            gate: None,
            reason: None,
            preview: None,
        };
        log.node_at(node, 0, payload, None);
    }

    fn found(log: &mut Log, node: NodeId, call: &str, is_error: bool) {
        let payload = Payload::ToolResult {
            call: call.to_owned(),
            output: vec![Part::Text {
                text: "{}".to_owned(),
            }],
            is_error,
        };
        log.node_at(node, 0, payload, None);
    }

    fn end(log: &mut Log, re: RecordRef, outcome: Outcome) {
        log.write(
            home().into(),
            Body::Ack {
                re,
                outcome,
                cut: false,
            },
        );
    }

    /// Logs a call of `model` for node `node` that used [`USAGE`], as its
    /// home logs a summary's, a title's or a prefill's.
    fn used(log: &mut Log, node: NodeId, model: &str) {
        let body = Body::Usage {
            chat: chat(),
            node,
            model: ModelId::from(model),
            usage: USAGE,
        };
        log.write(home().into(), body);
    }

    /// What the request of `message` cost, once it is over.
    fn cost(log: &Log, message: NodeId) -> Option<Cost> {
        let path = log.state.model.path(&chat());
        let at = path.iter().position(|node| node.id == message).unwrap();
        log.state.request_cost(chat(), message, &path[at + 1..])
    }

    /// A response without usage leaves its request no figure, unless it is
    /// the last of a request that its stop, failure or want of credit ended.
    #[test]
    fn a_response_without_usage_counts_only_where_it_ended_the_request() {
        let mut log = priced(HomeKind::Cloud);
        let re = ask(&mut log, id(3));
        respond(&mut log, id(4), Some(USAGE));
        respond(&mut log, id(5), None);
        assert_eq!(log.state.running_cost(&chat()), Some(spent(1)));
        end(&mut log, re, Outcome::Stopped);
        assert_eq!(cost(&log, id(3)), Some(spent(1)));

        let re = ask(&mut log, id(6));
        respond(&mut log, id(7), Some(USAGE));
        respond(&mut log, id(8), None);
        end(&mut log, re, Outcome::Done);
        assert_eq!(cost(&log, id(6)), None);

        let re = ask(&mut log, id(9));
        respond(&mut log, id(10), None);
        respond(&mut log, id(11), Some(USAGE));
        assert_eq!(log.state.running_cost(&chat()), None);
        end(&mut log, re, Outcome::Stopped);
        assert_eq!(cost(&log, id(9)), None);

        // The first exchange's reply, from before usage was kept.
        assert_eq!(cost(&log, id(1)), None);
        assert_eq!(cost(&log, id(3)), Some(spent(1)));
    }

    /// A search counts once the provider answered it: one that failed or
    /// has no answer counts as nothing, and one answered needs a price.
    #[test]
    fn a_search_counts_once_answered() {
        let mut log = priced(HomeKind::Cloud);
        let re = ask(&mut log, id(3));
        respond(&mut log, id(4), Some(USAGE));
        search(&mut log, id(5), "call_1");
        found(&mut log, id(6), "call_1", true);
        search(&mut log, id(7), "call_2");
        end(&mut log, re, Outcome::Stopped);
        assert_eq!(cost(&log, id(3)), Some(spent(1)));

        let re = ask(&mut log, id(8));
        search(&mut log, id(9), "call_3");
        found(&mut log, id(10), "call_3", false);
        end(&mut log, re, Outcome::Done);
        assert_eq!(cost(&log, id(8)), None);
    }

    /// A machine home's requests have a figure only while its status says
    /// it calls its models through a checker, as on lexe.bot's provider.
    #[test]
    fn a_machine_home_has_a_figure_while_its_models_are_charged() {
        let mut log = priced(HomeKind::Machine);
        let re = ask(&mut log, id(3));
        respond(&mut log, id(4), Some(USAGE));
        end(&mut log, re, Outcome::Done);
        assert_eq!(cost(&log, id(3)), None);

        let checks = [EnclaveCheck::Checking, EnclaveCheck::Direct];
        for models in checks {
            let charged = models != EnclaveCheck::Direct;
            let status = ToClient::Status {
                computer: ComputerState::Ready,
                runs: Vec::new(),
                sandbox: None,
                lexebot: None,
                update: None,
                halted: None,
                disk: None,
                changes_files: false,
                checks_writes: false,
                watches_files: false,
                has_trash: false,
                sets_secret_uses: false,
                stops_through: false,
                sets_effort: false,
                selects_model: false,
                shares_files: false,
                enforces_tee_only: false,
                incognito: false,
                no_computer: false,
                privacy_edit: None,
                reaches_outside_tee: false,
                enclaves: Some(Enclaves {
                    models,
                    search: None,
                }),
            };
            log.state.on_message(home(), status, 0);
            assert_eq!(cost(&log, id(3)).is_some(), charged);
        }
    }

    /// The calls that `usage` records name a request's nodes for count in
    /// its figure, as it runs and after: its message's in its first request
    /// alone, and not in a regenerate's.
    #[test]
    fn calls_off_the_path_count_in_their_request() {
        let mut log = priced(HomeKind::Cloud);
        let re = ask(&mut log, id(3));
        used(&mut log, id(3), MODEL);
        respond(&mut log, id(4), Some(USAGE));
        used(&mut log, id(4), MODEL);
        assert_eq!(log.state.running_cost(&chat()), Some(spent(3)));
        end(&mut log, re, Outcome::Done);
        used(&mut log, id(3), MODEL);
        assert_eq!(cost(&log, id(3)), Some(spent(4)));

        let again = Request::Regenerate { node: id(3) };
        let re = log.write(device(), asks(Some(chat()), again));
        let head = Body::Head {
            chat: chat(),
            head: Some(id(3)),
            re: None,
        };
        log.write(home().into(), head);
        respond(&mut log, id(5), Some(USAGE));
        assert_eq!(log.state.running_cost(&chat()), Some(spent(1)));
        end(&mut log, re, Outcome::Done);
        assert_eq!(cost(&log, id(3)), Some(spent(1)));

        // A call of a model with no price counts as nothing: the figure
        // stays.
        used(&mut log, id(5), "unpriced");
        assert_eq!(cost(&log, id(3)), Some(spent(1)));
    }

    /// A `usage` record changes nothing the person sees but the figure: the
    /// chat keeps its place in the list, and a chat read stays read, as
    /// when a title's lands after the person read the reply.
    #[test]
    fn a_usage_record_leaves_the_chat_as_it_was() {
        let mut log = priced(HomeKind::Cloud);
        let re = ask(&mut log, id(3));
        respond(&mut log, id(4), Some(USAGE));
        end(&mut log, re, Outcome::Done);
        let seen = log.state.model.seq();
        log.write(device(), Body::Read { chat: chat(), seen });
        assert!(!log.state.unread(&chat()));

        let listed = log.state.chat_summaries();
        used(&mut log, id(3), MODEL);
        assert_eq!(log.state.chat_summaries(), listed);
        assert!(!log.state.unread(&chat()));
        assert_eq!(cost(&log, id(3)), Some(spent(2)));
    }

    /// The running figure is what the turn wrote of the path's last
    /// request: a regenerate's counts not the replies it replaces.
    #[test]
    fn a_running_figure_counts_what_its_turn_wrote() {
        let mut log = priced(HomeKind::Cloud);
        let re = ask(&mut log, id(3));
        respond(&mut log, id(4), Some(USAGE));
        assert_eq!(cost(&log, id(3)), None);
        assert_eq!(log.state.running_cost(&chat()), Some(spent(1)));
        end(&mut log, re, Outcome::Done);
        assert_eq!(cost(&log, id(3)), Some(spent(1)));
        assert_eq!(log.state.running_cost(&chat()), None);

        let again = Request::Regenerate { node: id(3) };
        let re = log.write(device(), asks(Some(chat()), again));
        assert_eq!(cost(&log, id(3)), None);
        assert_eq!(log.state.running_cost(&chat()), Some(spent(0)));
        let head = Body::Head {
            chat: chat(),
            head: Some(id(3)),
            re: None,
        };
        log.write(home().into(), head);
        respond(&mut log, id(5), Some(USAGE));
        respond(&mut log, id(6), Some(USAGE));
        assert_eq!(log.state.running_cost(&chat()), Some(spent(2)));
        end(&mut log, re, Outcome::Done);
        assert_eq!(cost(&log, id(3)), Some(spent(2)));
    }

    /// Two expensive inputs can account for most of a batch of short
    /// replies. The other thirteen stay below the display threshold.
    #[test]
    fn labels_price_each_request_not_the_batch_average() {
        let mut log = priced(HomeKind::Cloud);
        log.state.prices.insert(
            ModelId::from(MODEL),
            ModelPrice {
                input_micro: 1_000_000,
                cached_input_micro: Some(20_000),
                output_micro: 2_000_000,
            },
        );
        let mut total = 0;
        for turn in 1..=15 {
            let message = id(2 * turn + 1);
            let re = ask(&mut log, message);
            let (input_tokens, cached_tokens) = match turn {
                2 => (11_275, 0),
                6 => (11_276, 0),
                _ => (12_010, 11_850),
            };
            let usage = Usage {
                input_tokens,
                cached_tokens,
                output_tokens: 1,
            };
            respond(&mut log, id(2 * turn + 2), Some(usage));
            end(&mut log, re, Outcome::Done);
            let cost = cost(&log, message).unwrap();
            total += cost.model_micro;
            let label = cost.view().map(|view| view.credits);
            let expected = matches!(turn, 2 | 6).then_some("12 credits");
            assert_eq!(label.as_deref(), expected, "turn {turn}");
        }
        assert_eq!(total, 27_742);
    }

    /// A request under a credit shows no figure, running or over, and one
    /// that reaches a credit shows it.
    #[test]
    fn a_request_under_a_credit_shows_none() {
        let mut log = priced(HomeKind::Cloud);
        let shown = |cost: Option<Cost>| Some(cost?.view()?.credits);
        // Tokens read at 0.9 micro-dollars each: 999, and 999.9 rounded up
        // to a credit.
        let requests = [(1_110, None, 3), (1_111, Some("1 credit"), 5)];
        for (input_tokens, credits, message) in requests {
            let usage = Usage {
                input_tokens,
                output_tokens: 0,
                cached_tokens: 0,
            };
            let credits = credits.map(str::to_owned);
            let re = ask(&mut log, id(message));
            respond(&mut log, id(message + 1), Some(usage));
            assert_eq!(shown(log.state.running_cost(&chat())), credits);
            end(&mut log, re, Outcome::Done);
            assert_eq!(shown(cost(&log, id(message))), credits);
        }
    }
}
