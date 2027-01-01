//! Shared copies from Files and chat approvals.

use lexe_bot_core::share::{ShareCall, ShareKey, ShareRecord};

use super::*;

pub(super) const TOOL: &str = "share_document";
pub(super) const SHARED: &str =
    "The copy was shared and the person has the link.";

impl World {
    pub(super) fn chat_snapshots(&mut self, now: u64) {
        let cloud = self.wake_cloud();
        self.home(cloud).shares_snapshots = true;
        let device = self.device.writer;
        let mut seed = Seeder::new(self, cloud, now - 300_000);
        seed.new_chat(
            device,
            "Help me plan a Saturday walk along the river.",
            "Saturday river walk",
        );
        seed.assistant(None, "Start at **Kingfisher Park** and follow the riverside path to the old bridge.\n\n- Allow about two hours.\n- Bring water and a light jacket.\n- Check the path after heavy rain.");
        seed.ack(Outcome::Done);
        seed.send(device, "Where could we stop for lunch?");
        seed.assistant(None, "There are picnic tables by the old bridge. If it rains, take the side street to the covered market and try the bakery.");
        seed.ack(Outcome::Done);
        seed.send(
            device,
            "Can you put that into a short plan I can send to everyone?",
        );
        seed.assistant(None, "Meet at **10 am at Kingfisher Park**. Walk along the river to the old bridge and have lunch there. If it rains, eat at the covered market. Bring water and a light jacket.");
        seed.ack(Outcome::Done);
    }

    pub(super) fn shared_links(&mut self, now: u64) {
        let cloud = self.wake_cloud();
        self.home(cloud).shares_files = true;
        let laptop = self
            .homes
            .values_mut()
            .find(|h| h.kind == HomeKind::Machine)
            .expect("Seeded");
        laptop.offline = true;
        let laptop = laptop.id;
        let at = now - 3_600_000;
        let file = record(laptop, "terms.txt", at, None);
        self.write(laptop.into(), at, Body::Share(file));

        let device = self.device.writer;
        let mut seed = Seeder::new(self, cloud, now - 300_000);
        seed.new_chat(device, "Share the summary.", "Share the notes");
        let call = seed.share_call("summary", "summary.md");
        seed.approve(device, true);
        let copy = record(cloud, "summary.md", seed.at, Some(call));
        seed.write(cloud.into(), Body::Share(copy));
        seed.tool_result("summary", SHARED, false);
        seed.ack(Outcome::Done);
        seed.send(device, "Share the interview too.");
        seed.share_call("interview", "interview.txt");
        // Cloud has already taken this send. Replaying it would skip
        // the approval that the send itself reached.
        let turn = seed.turn.expect("The interview request");
        self.home(cloud).taken.insert(turn);
    }
}

impl Seeder<'_> {
    fn share_call(&mut self, provider_call: &str, name: &str) -> ShareCall {
        let path = format!("~/notes/{name}");
        let call = self.node(Payload::ToolCall {
            name: TOOL.to_owned(),
            call: provider_call.to_owned(),
            input: json!({ "path": path }).to_string(),
            gate: Some(Gate::Approval),
            reason: None,
            preview: Some(format!(
                "Share this file\nAnyone with the link can read the shared \
                 copy.\nFile {name:?}\nPath {path:?}"
            )),
        });
        self.call = Some(call);
        ShareCall {
            chat: self.chat,
            call,
        }
    }
}

impl Ctx {
    pub(super) async fn publish_snapshot(
        &self,
        chat: ChatId,
        home: HomeId,
        review: NodeId,
        document: Document,
    ) {
        self.platform.sleep(Self::LATENCY).await;
        let mut world = self.lock();
        let fake = world.home(home);
        let result = if self.scenario == Scenario::ChatSnapshotFails
            || !fake.session
            || !fake.shares_snapshots
            || fake.model.chat(&chat).is_none_or(|chat| chat.home != home)
        {
            Err("Couldn't share this snapshot. Try again.".to_owned())
        } else {
            let copy = record(
                home,
                &document.metadata.file_name,
                self.platform.now_ms(),
                None,
            );
            let id = copy.id.clone();
            world.snapshots.insert(id.clone(), (chat, document));
            if let Some(client) = self.client.upgrade() {
                client.update_unseen(|account| {
                    account.state.snapshot_sources.insert(id.clone(), chat);
                });
            }
            self.write_locked(&mut world, home.into(), Body::Share(copy));
            Ok(id)
        };
        if let Some(client) = self.client.upgrade() {
            client.update_account(|account| {
                account.state.snapshot_finished(review, result)
            });
        }
    }

    pub(super) fn share_approved(
        &self,
        home: HomeId,
        chat: ChatId,
        call: NodeId,
        input: &str,
    ) {
        let input = serde_json::from_str::<Value>(input).expect("Seeded");
        let path = input["path"].as_str().expect("Seeded");
        let name = files::name(path);
        let source = Some(ShareCall { chat, call });
        let copy = record(home, name, self.platform.now_ms(), source);
        self.write(home, Body::Share(copy));
    }
}

pub(super) fn record(
    home: HomeId,
    name: &str,
    published_at: u64,
    source: Option<ShareCall>,
) -> ShareRecord {
    let mut rng = SysRng::new();
    let id = NodeId::from_rng(&mut rng).to_string();
    ShareRecord {
        home,
        id: id.parse().expect("32 hex digits"),
        key: ShareKey::from_rng(&mut rng),
        file_name: name.to_owned(),
        published_at,
        revision: ShareRecord::FIRST_REVISION,
        source,
    }
}
