//! Adding a computer to the account: this device's end of the handshake
//! that `lexebot login` starts ([`lexe_bot_core::attach`]). The device reads
//! what the computer asks, and replies once its user taps to add it, with
//! the keys of the computer's home, never `A`, so it refuses a computer
//! whose `lexebot` can't take them. It registers the computer with its home
//! key, and writes its `home` record, only once the computer's user typed
//! yes there.

use std::time::Duration;

use lexe_bot_core::{
    api::{
        AttachRead, AttachWrite, BotErrorKind, Empty, HomeStatus,
        PutHomeRequest,
    },
    attach::{
        AttachFlow, AttachMessage, DeviceAttach, DeviceReply, MachineHello,
    },
    keys::AttachSecret,
    log::{Body, Home, HomeKind},
};
use lexe_crypto::rng::SysRng;
use serde_json::Map;

use crate::{
    account::Asking,
    remote::{Ctx, TaskError, http::ApiError},
    view::{AttachState, ErrorView},
};

/// Why a flow ended short of adding its computer.
enum Ended {
    /// The link isn't this computer's, or its flow ran out.
    Expired,
    Failed(TaskError),
}

impl Ctx {
    /// Reads what the computer of flow `n` asks, with its link's `secret`,
    /// and shows it for the user to add or not.
    pub(super) async fn open_attach(&self, n: u64, secret: AttachSecret) {
        let flow = secret.derive_flow_id();
        let opened = async {
            let hello = self.attach_read(n, 1, flow).await?;
            let rng = &mut SysRng::new();
            let read = DeviceAttach::read_hello(rng, &secret, &hello);
            let (device, hello) = read.map_err(|_| Ended::Expired)?;
            if !hello.keys {
                let outdated = ErrorView::lexebot_outdated();
                return Err(Ended::Failed(TaskError::Other(outdated)));
            }
            // Adding a computer that names a home of the account would
            // rename that home at the server, though the log refuses the
            // new `home` record.
            if self.read_account(|a| a.state.home(&hello.home).is_some())? {
                return Err(Ended::Expired);
            }
            let name = hello.shown_name().ok_or(Ended::Expired)?;
            Ok(Asking {
                flow,
                device,
                hello,
                name,
            })
        };
        match opened.await {
            Ok(asking) => {
                self.update_account(|a| a.state.attach_asking(n, asking));
            }
            Err(ended) => self.attach_ended(n, Err(ended)),
        }
    }

    /// Replies to the computer of flow `n`, which `asking` holds, with what
    /// a home needs, then adds it if its user types yes there.
    pub(super) async fn approve_attach(&self, n: u64, asking: Asking) {
        let Asking {
            flow,
            device,
            hello,
            name,
        } = asking;
        let answered = async {
            let device_pk = self.lock().device.as_ref().map(|d| d.key_pair());
            let device_pk = *device_pk.ok_or(TaskError::Stopped)?.public_key();
            let account = self.read_account(|account| account.number)?;
            let reply = self.with_keys(|keys| DeviceReply {
                account,
                account_pk: *keys.account.public_key(),
                agent_secret: None,
                device_pk,
                keys: Some(
                    keys.seed
                        .derive_agent_secret()
                        .derive_machine_keys(&hello.home),
                ),
            })?;
            let (awaiting, message) =
                device.reply(&reply).map_err(|_| Ended::Expired)?;
            let token = self.token().await?;
            let write = AttachWrite { flow, message };
            self.bot
                .post::<_, Empty>("/attach/2", &write, Some(&token))
                .await?;

            let answer = self.attach_read(n, 3, flow).await?;
            let answer = awaiting.read_answer(&answer);
            if !answer.map_err(|_| Ended::Expired)?.accept {
                return Ok(AttachState::Declined);
            }
            let adding = AttachState::Adding { name: name.clone() };
            self.update_account(|a| a.state.attach_moved(n, adding));
            self.add_machine(&hello, &name)
                .await
                .map_err(Ended::adding)?;
            Ok(AttachState::Added { name })
        };
        let answered = answered.await;
        self.attach_ended(n, answered);
    }

    /// Ends flow `n` as run out if it still holds its link once a flow can
    /// last no longer.
    pub(super) async fn attach_deadline(&self, n: u64) {
        let life = Duration::from_secs(AttachFlow::LIFE_SECS);
        self.platform.sleep(life).await;
        self.update_account(|account| account.state.attach_held_out(n));
    }

    /// Registers the machine home `hello` asks for as `name`, as a new one
    /// with its home key, then writes its `home` record, which the outbox
    /// adds to the log.
    async fn add_machine(
        &self,
        hello: &MachineHello,
        name: &str,
    ) -> Result<(), TaskError> {
        let home = hello.home;
        let token = self.token().await?;
        let request = PutHomeRequest {
            kind: HomeKind::Machine,
            name: name.to_owned(),
            new: true,
            pk: Some(hello.home_pk),
        };
        let path = format!("/homes/{home}");
        self.bot
            .put::<_, HomeStatus>(&path, &request, Some(&token))
            .await?;

        let record = Body::Home(Home {
            home,
            home_kind: HomeKind::Machine.into(),
            name: name.to_owned(),
            pk: hello.home_pk,
            retired: false,
            rest: Map::new(),
        });
        let now = self.platform.now_ms();
        let written = self.update_account(|account| {
            account.state.write(now, record, &account.keys)
        });
        written
            .ok_or(TaskError::Stopped)?
            .map_err(TaskError::Other)?;
        self.outbox_changed();
        Ok(())
    }

    /// Message `i` of `flow`, which flow `n` reads while it is shown. A read
    /// that finds it no longer shown drops what it read.
    async fn attach_read(
        &self,
        n: u64,
        i: u8,
        flow: AttachFlow,
    ) -> Result<AttachMessage, Ended> {
        let flow = lexe_hex::hex::encode(flow.as_bytes());
        let path = format!("/attach/{i}?flow={flow}");
        loop {
            let token = self.token().await?;
            let read = self.bot.get::<AttachRead>(&path, Some(&token)).await?;
            if !self.read_account(|a| a.state.follows_attach(n))? {
                return Err(Ended::Failed(TaskError::Stopped));
            }
            if let Some(message) = read.message {
                return Ok(message);
            }
        }
    }

    /// Shows flow `n` as `ended` leaves it, while it is shown.
    fn attach_ended(&self, n: u64, ended: Result<AttachState, Ended>) {
        let state = match ended {
            Ok(state) => state,
            Err(Ended::Expired) => AttachState::Expired,
            Err(Ended::Failed(TaskError::Stopped)) => return,
            Err(Ended::Failed(e)) => AttachState::Failed { error: e.view() },
        };
        self.update_account(|a| a.state.attach_moved(n, state));
    }
}

impl From<TaskError> for Ended {
    fn from(e: TaskError) -> Self {
        match e {
            TaskError::Api(e) => e.into(),
            e => Self::Failed(e),
        }
    }
}

impl Ended {
    /// How adding the computer ended, on `e`. The backend refuses to add a
    /// home the account has, which this device's view of the log may not
    /// show yet. The computer named it, so its link isn't valid, as when
    /// the view shows it. Any other refusal, a 404 among them, is the
    /// backend's own.
    fn adding(e: TaskError) -> Self {
        match &e {
            TaskError::Api(api)
                if api.bot_kind() == Some(BotErrorKind::Conflict) =>
                Self::Expired,
            _ => Self::Failed(e),
        }
    }
}

/// The mailbox answers 404 for a flow unknown, ended or taken.
impl From<ApiError> for Ended {
    fn from(e: ApiError) -> Self {
        match e.bot_kind() {
            Some(BotErrorKind::NotFound) => Self::Expired,
            _ => Self::Failed(TaskError::Api(e)),
        }
    }
}
