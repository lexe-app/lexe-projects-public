//! Shared copies from Files and chat approvals.

use lexe_bot_core::share::{ShareCall, ShareKey, ShareRecord};

use super::*;

pub(super) const TOOL: &str = "share_document";
pub(super) const SHARED: &str =
    "The copy was shared and the person has the link.";

impl World {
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
