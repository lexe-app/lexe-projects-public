//! Starts hostd and serves until shutdown.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, bail, ensure};
use axum_server::{
    accept::NoDelayAcceptor,
    tls_rustls::{RustlsAcceptor, RustlsConfig},
};
use lexe_cloud_core::{hostd_api::ControlToken, key_service::TargetPolicy};
use lexe_sha256::sha256;
use lexe_tokio::{notify_once::NotifyOnce, task::LxTask};
use secrecy::ExposeSecret;
use serde::de::DeserializeOwned;

use crate::{
    api::{self, Release, RouterState},
    azure::AzureCvm,
    cli::{Args, PlatformArg},
    desktop::Servers,
    key_service::KeyService,
    load::Load,
    platform::Platform,
    provision::ProvisionKeys,
    role::HostRole,
    runner::{FakeRunner, Runner, SystemdRunner},
    services::{ChildServices, SystemdServices},
    session::Sessions,
    tenants::Tenants,
    tls,
};

pub async fn run(args: Args, mut shutdown: NotifyOnce) -> anyhow::Result<()> {
    let release = helpers::read_json::<Release>(&args.release_file)?;
    let version = &release.version;
    let kind = if release.debug { "debug" } else { "production" };
    tracing::info!("Release {version}, {kind} image");

    let key_service_policy = args
        .key_service
        .as_deref()
        .map(helpers::read_json::<TargetPolicy>)
        .transpose()?;
    let fake_policy = matches!(key_service_policy, Some(TargetPolicy::Fake));
    ensure!(
        !fake_policy || matches!(args.platform, PlatformArg::None),
        "A fake key service policy is for --platform none only"
    );

    let (platform, runner, vnc, audio, browser) = match args.platform {
        PlatformArg::AzureCvm => {
            let ca_bundle = args.azure_vtpm_ca.expect("clap requires it");
            let ca_bundle = fs::read(&ca_bundle)
                .context("Failed to read the Azure vTPM CA bundle")?;
            let azure = Arc::new(AzureCvm::new(&ca_bundle)?);
            let platform = Platform::AzureCvm(azure.clone());
            let names = args
                .services
                .into_iter()
                .map(|(name, command)| match command {
                    None => Ok(name),
                    Some(_) =>
                        bail!("--service {name} runs its unit, not a command"),
                })
                .collect::<anyhow::Result<BTreeSet<_>>>()?;
            let services = SystemdServices::new(names);
            let runner = SystemdRunner::new(args.data_disks, azure, services);
            let runner = Runner::Systemd(runner);
            let containers = Servers::Containers;
            (platform, runner, containers, containers, containers)
        }
        PlatformArg::None => {
            tracing::warn!(
                "--platform none: serving FAKE evidence and tenants"
            );
            let commands = args
                .services
                .into_iter()
                .map(|(name, command)| match command {
                    Some(command) => Ok((name, command)),
                    None => bail!("--service {name} needs =<command>"),
                })
                .collect::<anyhow::Result<BTreeMap<_, _>>>()?;
            let tenant_addr = args.fake_desktop.ip();
            let services = ChildServices::new(commands, tenant_addr)?;
            let runner = Runner::Fake(FakeRunner::new(services)?);
            let vnc = Servers::Fake(args.fake_desktop);
            let audio = Servers::Fake(args.fake_audio);
            let browser = Servers::Fake(args.fake_browser);
            (Platform::Fake, runner, vnc, audio, browser)
        }
    };

    // The control plane's token is in the user data it created the VM
    // with, unless a file gives it.
    let control_token = match (&args.control_token_file, &platform) {
        (Some(path), _) => {
            let token = fs::read_to_string(path)
                .context("Failed to read the control token file")?;
            let token = token.trim();
            ensure!(!token.is_empty(), "Empty control token file");
            Some(ControlToken::new(token.to_owned()))
        }
        (None, Platform::AzureCvm(azure)) => azure
            .user_data()
            .await
            .context("Failed to read the VM's user data")?
            .map(ControlToken::new),
        (None, Platform::Fake) => None,
    };
    let control_token = control_token
        .map(|token| sha256::digest(token.expose_secret().as_bytes()));
    if control_token.is_none() {
        tracing::warn!("No control token: nothing may list or sleep tenants");
    }
    let platform = Arc::new(platform);

    // A previous hostd's tenants have no keys here anymore, so they go.
    let tenants = Arc::new(Tenants::new(args.slots.clone(), runner));
    tenants.reset().await;

    // The boot's evidence is fetched now so the first client needn't wait,
    // and again on demand if this fails.
    LxTask::spawn("prefetch boot evidence", {
        let platform = platform.clone();
        async move {
            if let Err(e) = platform.prefetch().await {
                tracing::error!("No boot evidence yet: {e:#}");
            }
        }
    })
    .detach();

    let (tls_config, tls_cert, host_key) = tls::generate()?;
    tracing::info!("TLS certificate SHA-256: {tls_cert}");
    let host_key = Arc::new(host_key);
    let key_service = key_service_policy.map(|policy| {
        const SECS_PER_DAY: u64 = 24 * 60 * 60;
        tracing::info!("Running the key service");
        let deposit_lifetime =
            Duration::from_secs(args.deposit_days * SECS_PER_DAY);
        let key_service = KeyService::new(
            host_key.clone(),
            policy,
            release.version.clone(),
            args.max_deposits,
            deposit_lifetime,
        );
        Arc::new(key_service)
    });

    let role = HostRole::start(platform.role_register()).await;
    let state = RouterState {
        platform,
        release: Arc::new(release),
        tls_cert,
        tenants: tenants.clone(),
        control_token,
        sessions: Arc::new(Sessions::new(host_key.clone())),
        provision_keys: Arc::new(ProvisionKeys::new(host_key)),
        key_service,
        role: Arc::new(role),
        vnc,
        audio,
        browser,
        load: Arc::new(Load::new("/".into(), args.slots)),
    };

    const SHUTDOWN_GRACE_PERIOD: Duration = Duration::from_secs(3);
    let handle = axum_server::Handle::new();
    LxTask::spawn("graceful shutdown", {
        let handle = handle.clone();
        async move {
            shutdown.recv().await;
            tracing::info!("Shutting down");
            handle.graceful_shutdown(Some(SHUTDOWN_GRACE_PERIOD));
        }
    })
    .detach();

    // Disable Nagle's algorithm, which would hold the desktop's small
    // messages, such as a sound packet or a key's echo, for a delayed ACK.
    let tls = RustlsAcceptor::new(RustlsConfig::from_config(tls_config))
        .acceptor(NoDelayAcceptor::new());
    let listen = args.listen;
    tracing::info!("Listening on https://{listen}");
    let served = axum_server::bind(listen)
        .acceptor(tls)
        .handle(handle)
        .serve(api::router(state).into_make_service())
        .await
        .context("Server error");

    // Tenants live only as long as hostd.
    tenants.sleep_all().await;
    served
}

mod helpers {
    use super::*;

    pub(super) fn read_json<T: DeserializeOwned>(
        path: &Path,
    ) -> anyhow::Result<T> {
        let display = path.display();
        let json = fs::read(path)
            .with_context(|| format!("Failed to read {display}"))?;
        serde_json::from_slice(&json)
            .with_context(|| format!("Failed to parse {display}"))
    }
}
