//! The cloud home's desktop, as a
//! [`DesktopView`](crate::desktop_view::DesktopView) asks for it: its host,
//! whose attestation lexe.cloud's relay passes on for a fresh nonce, verified
//! as provisioning verifies it; and its screen, opened under a session that
//! host's attested key signed for the screen alone.

use std::time::Duration;

use lexe_cloud_attest::Expect;
use lexe_cloud_core::{
    attest::Nonce,
    hostd_api::HostdErrorKind,
    session::{
        self, AgreeError, ClientKey, SessionRequest, SessionResponse,
        StreamKind,
    },
};
use lexe_crypto::rng::{RngExt, SysRng};
use ring::rand::SystemRandom;

use crate::{
    desktop_view::{DesktopFailure, DesktopHost, DesktopStream, MAX_MESSAGE},
    remote::{
        Ctx, TaskError,
        http::{ApiError, Server},
    },
    verification::Host,
};

impl Ctx {
    /// How long the screen's socket may say nothing before it is taken for
    /// dead. Natively, over two of the relay's keepalive pings. A page sees
    /// no pings, and a still desktop may send nothing for long, so the web
    /// waits a day, within what a browser's timer can.
    const SCREEN_READ_IDLE: Duration = match cfg!(target_arch = "wasm32") {
        true => Duration::from_secs(24 * 60 * 60),
        false => Duration::from_secs(75),
    };

    /// The cloud home's desktop's host, attested for a fresh nonce, once
    /// the desktop is awake on it.
    pub(super) async fn desktop_host(
        &self,
    ) -> Result<DesktopHost, DesktopFailure> {
        let desktop = self.read_desktop().await.map_err(failed)?;
        let Some(desktop) = desktop.filter(|d| !d.asleep()) else {
            return Err(DesktopFailure::Asleep);
        };
        let Some(placement) = desktop.placement.filter(|p| p.host_ready) else {
            let why =
                "The desktop's server isn't running yet. Try again.".to_owned();
            return Err(DesktopFailure::Failed { why });
        };

        let nonce = Nonce::new(SysRng::new().gen_bytes());
        let instance = desktop.instance_id;
        let path = format!("/relay/{instance}/attest");
        let host = Host::CloudHome;
        let attested = self
            .verify_relayed(&path, nonce, host, Expect::AnyHost)
            .await
            .map_err(|e| match e {
                // Only the checks fail as `Other`.
                TaskError::Other(e) =>
                    DesktopFailure::Untrusted { why: e.message },
                e => failed(e),
            })?;
        Ok(DesktopHost {
            instance,
            container: placement.container_id,
            nonce,
            cert_key: attested.host_pk,
        })
    }

    /// Agrees a session for the screen with `host`, whose attested key must
    /// sign it for the screen alone, and opens the screen under it.
    pub(super) async fn desktop_stream(
        &self,
        host: DesktopHost,
    ) -> Result<DesktopStream, DesktopFailure> {
        let token = self.cloud_token().await.map_err(failed)?;
        let client_key = ClientKey::generate(&SystemRandom::new());
        let request = self
            .with_keys(|keys| {
                SessionRequest::sign(
                    &keys.root.derive_user_key_pair(),
                    host.container,
                    *client_key.pk(),
                    host.nonce,
                )
            })
            .map_err(failed)?
            .bind(StreamKind::Screen);
        let instance = host.instance;
        let path = format!("/relay/{instance}/session");
        let response = self
            .cloud
            .post::<_, SessionResponse>(&path, &request, Some(&token))
            .await
            .map_err(|e| match e {
                // The host's own refusal, which it gives until the container
                // runs, as the container gets its owner only then.
                ApiError::Refused {
                    server: Server::Cloud,
                    status: Some(403),
                    code,
                    message,
                    ..
                } if code == HostdErrorKind::NotOwner.code() =>
                    DesktopFailure::Refused { why: message },
                e => failed(e.into()),
            })?;
        let key =
            session::agree(&request, &response, client_key, &host.cert_key)
                .map_err(|e| match e {
                    // The attested host signed, for no stream: a host older
                    // than the binding, not a forger, who
                    // can't sign at all.
                    AgreeError::Unbound =>
                        DesktopFailure::Failed { why: e.to_string() },
                    AgreeError::BadSig | AgreeError::BadHostPk => {
                        let host = Host::CloudHome.name();
                        let why = format!("{host} failed a check: {e}");
                        DesktopFailure::Untrusted { why }
                    }
                })?;

        let ws = self.config.cloud_url.replacen("http", "ws", 1);
        let session = response.session_id;
        let url = format!(
            "{ws}/api/v1/relay/{instance}/desktop?session={session}\
             &reports_input=true"
        );
        let connect =
            self.platform
                .connect(url, MAX_MESSAGE, Self::SCREEN_READ_IDLE);
        // The error, which names the address, stays out of the log.
        let socket = connect.await.map_err(|_| {
            let unreachable = self.cloud.unreachable("the desktop's screen");
            failed(unreachable.into())
        })?;
        Ok(DesktopStream {
            socket,
            key,
            #[cfg(feature = "fake")]
            skip: None,
        })
    }
}

/// `e`, as a failure a later attempt may not meet.
fn failed(e: TaskError) -> DesktopFailure {
    DesktopFailure::Failed {
        why: e.view().message,
    }
}
