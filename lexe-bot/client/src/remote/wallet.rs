//! Connecting a wallet, by LexeConnect or Nostr Wallet Connect, and
//! removing it. A flow starts at the server, which gives the link the
//! user opens in their wallet; then it is read until the server says the
//! wallet is connected or refused, or the flow expired. Only the server's
//! word connects a wallet.

use std::time::Duration;

use lexe_bot_core::api::{
    BotErrorKind, ConnectFlow, ConnectStarted, ConnectState as FlowState,
    Empty, LexeStartRequest, NwcCompleteRequest, NwcPasteRequest,
    NwcStartRequest, NwcWallet, WalletStatus,
};

use crate::{
    client::ConnectTo,
    intent::Secret,
    remote::{Ctx, TaskError, http::ApiError},
    view::{ConnectState, ErrorKind, ErrorView},
};

impl Ctx {
    /// How often a flow is read.
    const FLOW_POLL: Duration = match cfg!(test) {
        true => Duration::from_millis(200),
        false => Duration::from_secs(3),
    };
    /// How long a flow lasts at the server.
    const FLOW_LIFE: Duration = match cfg!(test) {
        true => Duration::from_secs(2),
        false => Duration::from_secs(10 * 60),
    };
    /// How long past its end, by this device's clock, a flow the server
    /// still has as pending is read, before it shows expired.
    const FLOW_GRACE: Duration = match cfg!(test) {
        true => Duration::from_secs(1),
        false => Duration::from_secs(60),
    };

    /// Starts flow `n`, which connects a wallet by NWC, picked as `nwc`, or
    /// else by LexeConnect, as `to` says; then reads it until it ends.
    pub(super) async fn connect_wallet(
        &self,
        n: u64,
        nwc: Option<NwcWallet>,
        to: ConnectTo,
    ) {
        let started = async {
            let token = self.token().await?;
            let wallets = helpers::wallets(to);
            let replaces = to.replaces();
            let started = match nwc {
                Some(wallet) => {
                    let request = NwcStartRequest { wallet, replaces };
                    let path = format!("{wallets}/nwc/start");
                    self.bot.post(&path, &request, Some(&token)).await?
                }
                None => {
                    let request = LexeStartRequest { replaces };
                    let path = format!("{wallets}/lexe/start");
                    self.bot.post(&path, &request, Some(&token)).await?
                }
            };
            Ok::<ConnectStarted, TaskError>(started)
        };
        let ConnectStarted { flow_id, link } = match started.await {
            Ok(started) => started,
            Err(e) => {
                let failed = ConnectState::Failed { error: e.view() };
                return self.connect_ended(n, failed);
            }
        };
        let expires_at = self.now_secs() + Self::FLOW_LIFE.as_secs();
        let opened = self.update_account(|account| {
            let flow_id = flow_id.clone();
            account.state.connect_opened(n, flow_id, link, expires_at)
        });
        if opened == Some(true) {
            self.follow_flow(n, &flow_id, expires_at).await;
        }
    }

    /// Completes flow `n`, the server's `flow_id`, with the `approval` its
    /// wallet's page returned, then reads it until it ends. Sent again, as
    /// by a page reloaded, it answers with the flow as it is.
    pub(super) async fn complete_connect(
        &self,
        n: u64,
        flow_id: String,
        approval: NwcCompleteRequest,
    ) {
        let completed = async {
            let token = self.token().await?;
            let path = format!("/wallet/nwc/flows/{flow_id}/complete");
            let flow = self.bot.post(&path, &approval, Some(&token));
            Ok::<ConnectFlow, TaskError>(flow.await?)
        };
        match completed.await {
            Ok(flow) =>
                if !self.flow_read(n, flow).await {
                    return;
                },
            // Unanswered, it may have gone through, as a read would show.
            Err(TaskError::Api(ApiError::Network { .. })) => (),
            Err(e) => {
                let failed = ConnectState::Failed { error: e.view() };
                return self.connect_ended(n, failed);
            }
        }
        // A flow another page started began at most this long ago.
        let expires_at = self.now_secs() + Self::FLOW_LIFE.as_secs();
        self.follow_flow(n, &flow_id, expires_at).await;
    }

    /// Reads flow `n`, the server's `flow_id`, while it is shown, until the
    /// server says it ended, or it is past `expires_at`, in unix seconds,
    /// and the grace after.
    async fn follow_flow(&self, n: u64, flow_id: &str, expires_at: u64) {
        let ends_at = expires_at + Self::FLOW_GRACE.as_secs();
        loop {
            self.platform.sleep(Self::FLOW_POLL).await;
            let follows = self.read_account(|a| a.state.follows_connect(n));
            if !follows.unwrap_or(false) {
                return;
            }
            if self.now_secs() > ends_at {
                return self.connect_ended(n, ConnectState::Expired);
            }
            let read = async {
                let token = self.token().await?;
                let path = format!("/wallet/flows/{flow_id}");
                Ok::<ConnectFlow, TaskError>(
                    self.bot.get(&path, Some(&token)).await?,
                )
            };
            match read.await {
                Ok(flow) =>
                    if !self.flow_read(n, flow).await {
                        return;
                    },
                // The server forgot it, as on a restart.
                Err(TaskError::Api(e))
                    if e.bot_kind() == Some(BotErrorKind::NotFound) =>
                {
                    let error = "lexe.bot no longer has this request to \
                                 connect a wallet. Start again.";
                    let error = ErrorView::new(ErrorKind::Other, error);
                    let failed = ConnectState::Failed { error };
                    return self.connect_ended(n, failed);
                }
                Err(TaskError::Stopped) => return,
                // A failed read isn't a failed flow: read again later.
                Err(_) => (),
            }
        }
    }

    /// Takes the server's word on flow `n`: returns whether it is still
    /// pending. Once granted, the account is read for its wallet.
    async fn flow_read(&self, n: u64, flow: ConnectFlow) -> bool {
        let ended = match flow.state {
            FlowState::Pending => return true,
            FlowState::Granted => {
                let _ = self.read_bot_account().await;
                self.update_account(|account| {
                    account.state.wallet_connected(n, None);
                });
                return false;
            }
            FlowState::Rejected => ConnectState::Rejected { why: flow.detail },
            FlowState::Expired => ConnectState::Expired,
            FlowState::Unknown => {
                let error = "The request to connect a wallet is in a state \
                             this version doesn't know.";
                let error = ErrorView::new(ErrorKind::Other, error);
                ConnectState::Failed { error }
            }
        };
        self.connect_ended(n, ended);
        false
    }

    /// Connects, as flow `n`, the wallet whose connection string the user
    /// pasted, `uri`, from `wallet` if they said, as `to` says; then reads
    /// the account for it. A failure shows the server's words, which never
    /// echo the string.
    pub(super) async fn paste_wallet(
        &self,
        n: u64,
        uri: Secret,
        wallet: Option<NwcWallet>,
        to: ConnectTo,
    ) {
        let pasted = async {
            let token = self.token().await?;
            let path = format!("{}/nwc", helpers::wallets(to));
            let request = NwcPasteRequest {
                uri: uri.expose().to_owned(),
                wallet,
                replaces: to.replaces(),
            };
            let wallet = self.bot.post(&path, &request, Some(&token));
            Ok::<WalletStatus, TaskError>(wallet.await?)
        };
        match pasted.await {
            // An older server names no wallet: id 0.
            Ok(wallet) => {
                let _ = self.read_bot_account().await;
                let named = Some(wallet.id).filter(|id| *id != 0);
                self.update_account(|account| {
                    account.state.wallet_connected(n, named);
                });
            }
            Err(e) => {
                let failed = ConnectState::Failed { error: e.view() };
                self.connect_ended(n, failed);
            }
        }
    }

    /// Shows flow `n` ended as `state`, while it is shown.
    fn connect_ended(&self, n: u64, state: ConnectState) {
        self.update_account(|account| account.state.connect_ended(n, state));
    }

    /// Disconnects the wallet, then reads the account without it. A wallet
    /// already gone, as another device's disconnect makes it, is no error.
    pub(super) async fn disconnect_wallet(&self) {
        let deleted = async {
            let token = self.token().await?;
            let deleted = self.bot.delete::<Empty>("/wallet", Some(&token));
            Ok::<_, TaskError>(deleted.await?)
        };
        match deleted.await {
            Ok(Empty {}) => (),
            Err(TaskError::Api(e))
                if e.bot_kind() == Some(BotErrorKind::NotFound) =>
                (),
            Err(e) => self.error(e),
        }
        let _ = self.read_bot_account().await;
    }

    /// Removes the wallet whose id is `id`, a change. One already gone, as
    /// another device's removal makes it, is no error.
    pub(super) async fn remove_wallet(&self, id: i64) {
        let removed = async {
            let token = self.token().await?;
            let path = format!("/wallets/{id}");
            self.bot.delete::<Empty>(&path, Some(&token)).await?;
            Ok::<_, TaskError>(())
        };
        let removed = match removed.await {
            Err(TaskError::Api(e))
                if e.bot_kind() == Some(BotErrorKind::NotFound) =>
                Ok(()),
            removed => removed,
        };
        self.change_made(removed).await;
    }
}

mod helpers {
    use crate::client::ConnectTo;

    /// Where the routes that connect a wallet `to` are.
    pub(super) fn wallets(to: ConnectTo) -> &'static str {
        match to {
            ConnectTo::Default => "/wallet",
            ConnectTo::Wallets { .. } => "/wallets",
        }
    }
}
