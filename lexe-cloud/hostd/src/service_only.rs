//! Homes awake without their desktop ("service-only"): a container service
//! alone, with no container, instance volume or data disk, in one of the
//! host's slots for these homes (`lexe-cloud.serviceOnlySlots`). Provisioning
//! claims a free slot and starts the service's unit there with the secret the
//! request carries, which is the service's own and never the host secret.
//! Sleeping stops the unit and frees the slot. As with containers, nothing
//! outlives hostd: it starts with every slot empty, and sleeps every home when
//! it stops.

use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use lexe_cloud_core::{
    hostd_api::{
        ContainerService, ServiceOnlyRequest, ServiceOnlyState,
        ServiceOnlyStatus, ServiceStatus,
    },
    ids::ServiceOnlyId,
};
use lexe_sha256::sha256;
use secrecy::ExposeSecret;

use crate::{
    containers::{Slept, now_ms},
    runner::Runner,
    services::{ServiceHome, ServiceStart},
};

pub struct ServiceOnlyHomes {
    runner: Arc<Runner>,
    /// The services a home may run (`--service-only-service`).
    services: BTreeSet<String>,
    /// Every service-only slot, with its home.
    slots: Mutex<Vec<Slot>>,
    /// Serializes what starts and stops the homes.
    ops: tokio::sync::Mutex<()>,
    /// A home's id is new at every wake, so a request for one of these comes
    /// from a wake that is over, and is refused.
    slept: Slept<ServiceOnlyId>,
    /// Set as hostd shuts down, under the `slots` lock, after which nothing
    /// is claimed.
    shutting_down: AtomicBool,
}

/// Why a home awake without its desktop did not provision or sleep.
#[derive(Debug, thiserror::Error)]
pub enum ServiceOnlyError {
    #[error("No home {0} awake without its desktop on this host")]
    NotFound(ServiceOnlyId),
    #[error("Home {0} runs with another service, config or secret")]
    Conflict(ServiceOnlyId),
    #[error("No free slot on this host for a home without its desktop")]
    NoFreeSlot,
    #[error("This host runs no service {0} for a home without its desktop")]
    UnknownService(String),
    #[error("Home {0} was put to sleep; a new wake has a new id")]
    Slept(ServiceOnlyId),
    #[error("hostd is shutting down")]
    ShuttingDown,
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

struct Slot {
    name: String,
    home: Option<Home>,
}

/// A home in its slot.
struct Home {
    status: ServiceOnlyStatus,
    /// What the request that started it asked for.
    asked: Asked,
}

/// What a request asks for, beside its id.
#[derive(Eq, PartialEq)]
struct Asked {
    service: ContainerService,
    /// The SHA-256 of its service secret.
    secret: sha256::Hash,
}

/// What a request gets in [`ServiceOnlyHomes::claim_slot`].
enum Claim {
    /// The home runs already, as the request asks.
    Running(ServiceOnlyStatus),
    /// This slot, now claimed for the home.
    Claimed(String),
}

impl ServiceOnlyHomes {
    /// The service-only `slots`, whose homes may run `services`, which the
    /// runner has.
    pub fn new(
        slots: Vec<String>,
        services: BTreeSet<String>,
        runner: Arc<Runner>,
    ) -> Self {
        let slots = slots
            .into_iter()
            .map(|name| Slot { name, home: None })
            .collect();
        Self {
            runner,
            services,
            slots: Mutex::new(slots),
            ops: tokio::sync::Mutex::new(()),
            slept: Slept::default(),
            shutting_down: AtomicBool::new(false),
        }
    }

    /// Clears the slots of whatever a previous hostd left there.
    pub async fn reset(&self) {
        let names = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .map(|slot| slot.name.clone())
            .collect::<Vec<_>>();
        self.runner.reset_services(&names).await
    }

    /// Starts `req`'s service in a free slot, and returns the home once its
    /// service has started, or with why it didn't. A home that failed starts
    /// again in its slot. One that runs already is returned as it is, if
    /// `req` asks for what it runs with.
    pub async fn provision(
        &self,
        req: &ServiceOnlyRequest,
    ) -> Result<ServiceOnlyStatus, ServiceOnlyError> {
        let service = req.service();
        if !self.services.contains(service.name()) {
            let name = service.name().to_owned();
            return Err(ServiceOnlyError::UnknownService(name));
        }

        let _ops = self.ops.lock().await;
        let slot = match self.claim_slot(req)? {
            Claim::Running(status) => return Ok(self.check(status).await),
            Claim::Claimed(slot) => slot,
        };
        let id = req.id();
        tracing::info!("Starting home {id} without its desktop in {slot}");

        // Whatever a failed start left in the slot goes first.
        let start = ServiceStart {
            slot: &slot,
            home: ServiceHome::ServiceOnly(id),
            service,
            secret: req.service_secret(),
        };
        let started = match self.runner.stop_service(&slot).await {
            Ok(()) => self.runner.start_service(start).await,
            Err(e) => Err(e),
        };
        if let Err(err) = started {
            tracing::warn!("Home {id} in {slot} failed to start: {err:#}");
            let message = match self.runner.stop_service(&slot).await {
                Ok(()) => format!("{err:#}"),
                Err(stop_err) =>
                    format!("{err:#}, then failed to stop: {stop_err:#}"),
            };
            self.set_state(&slot, ServiceOnlyState::Failed { message });
            return Err(err.into());
        }
        let status = self.set_state(&slot, ServiceOnlyState::Running);
        tracing::info!("Home {id} runs without its desktop in {slot}");
        Ok(status)
    }

    /// Stops a home's service, and frees its slot.
    pub async fn sleep(
        &self,
        id: &ServiceOnlyId,
    ) -> Result<(), ServiceOnlyError> {
        let _ops = self.ops.lock().await;
        let slot = self
            .find(id, |home| home.status.slot.clone())
            .ok_or(ServiceOnlyError::NotFound(*id))?;

        self.slept.remember(*id);
        if let Err(e) = self.runner.stop_service(&slot).await {
            let message = format!("Failed to sleep: {e:#}");
            self.set_state(&slot, ServiceOnlyState::Failed { message });
            return Err(e.into());
        }
        tracing::info!("Home {id}, awake without its desktop, sleeps");
        let mut slots = self.slots.lock().unwrap();
        if let Some(slot) = slots.iter_mut().find(|s| s.name == slot) {
            slot.home = None;
        }
        Ok(())
    }

    /// Sleeps every home, for shutdown, after which nothing is claimed.
    pub async fn sleep_all(&self) {
        let ids = {
            let slots = self.slots.lock().unwrap();
            self.shutting_down.store(true, Ordering::Relaxed);
            slots
                .iter()
                .filter_map(|slot| slot.home.as_ref())
                .map(|home| home.status.id)
                .collect::<Vec<_>>()
        };
        for id in ids {
            if let Err(e) = self.sleep(&id).await {
                tracing::error!("Home {id} did not sleep: {e:#}");
            }
        }
    }

    /// Every home on the host, as [`Self::status`] gives each.
    pub async fn list(&self) -> Vec<ServiceOnlyStatus> {
        let homes = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .filter_map(|slot| slot.home.as_ref())
            .map(|home| home.status.clone())
            .collect::<Vec<_>>();
        let mut checked = Vec::with_capacity(homes.len());
        for home in homes {
            checked.push(self.check(home).await);
        }
        checked
    }

    /// The home, with whether its service runs.
    pub async fn status(
        &self,
        id: &ServiceOnlyId,
    ) -> Option<ServiceOnlyStatus> {
        let status = self.find(id, |home| home.status.clone())?;
        Some(self.check(status).await)
    }

    /// Refuses a key for a home that provisioning would refuse, before
    /// anything opens: one slept, one for which no slot is free, or any once
    /// hostd shuts down.
    pub fn check_key(
        &self,
        id: &ServiceOnlyId,
    ) -> Result<(), ServiceOnlyError> {
        let slots = self.slots.lock().unwrap();
        self.check_live(id)?;
        let has_slot = slots.iter().any(|slot| match &slot.home {
            Some(home) => home.status.id == *id,
            None => true,
        });
        if !has_slot {
            return Err(ServiceOnlyError::NoFreeSlot);
        }
        Ok(())
    }

    /// Calls `f` with home `id`, if the host has it.
    fn find<T>(
        &self,
        id: &ServiceOnlyId,
        f: impl FnOnce(&Home) -> T,
    ) -> Option<T> {
        let slots = self.slots.lock().unwrap();
        slots
            .iter()
            .filter_map(|slot| slot.home.as_ref())
            .find(|home| home.status.id == *id)
            .map(f)
    }

    /// `status` with whether its service runs.
    async fn check(&self, mut status: ServiceOnlyStatus) -> ServiceOnlyStatus {
        let (slot, service) = (&status.slot, &mut status.service);
        match self.runner.service_running(slot, &service.name).await {
            Ok(running) => service.running = running,
            Err(e) =>
                tracing::warn!("Failed to check the service in {slot}: {e:#}"),
        }
        status
    }

    /// Claims the slot `req`'s home gets: its own, if it failed, or else a
    /// free one; unless it runs already. The caller holds `ops`, so no home
    /// is starting.
    fn claim_slot(
        &self,
        req: &ServiceOnlyRequest,
    ) -> Result<Claim, ServiceOnlyError> {
        let id = req.id();
        let asked = Asked {
            service: req.service().clone(),
            secret: sha256::digest(req.service_secret().expose_secret()),
        };
        let mut slots = self.slots.lock().unwrap();
        self.check_live(id)?;
        let own = slots.iter().position(|slot| {
            slot.home.as_ref().is_some_and(|home| home.status.id == *id)
        });
        let index = match own {
            Some(index) => {
                let home = slots[index].home.as_ref().expect("Found");
                match &home.status.state {
                    ServiceOnlyState::Running if home.asked == asked =>
                        return Ok(Claim::Running(home.status.clone())),
                    ServiceOnlyState::Running | ServiceOnlyState::Starting =>
                        return Err(ServiceOnlyError::Conflict(*id)),
                    ServiceOnlyState::Failed { .. } => index,
                }
            }
            None => slots
                .iter()
                .position(|slot| slot.home.is_none())
                .ok_or(ServiceOnlyError::NoFreeSlot)?,
        };

        let slot = &mut slots[index];
        let status = ServiceOnlyStatus {
            id: *id,
            slot: slot.name.clone(),
            service: ServiceStatus {
                name: asked.service.name().to_owned(),
                running: false,
            },
            state: ServiceOnlyState::Starting,
            since: now_ms(),
        };
        slot.home = Some(Home { status, asked });
        Ok(Claim::Claimed(slot.name.clone()))
    }

    /// Refuses a home slept before, and every home once hostd shuts down. The
    /// caller holds the `slots` lock, under which hostd starts to shut down.
    fn check_live(&self, id: &ServiceOnlyId) -> Result<(), ServiceOnlyError> {
        if self.shutting_down.load(Ordering::Relaxed) {
            return Err(ServiceOnlyError::ShuttingDown);
        }
        if self.slept.contains(id) {
            return Err(ServiceOnlyError::Slept(*id));
        }
        Ok(())
    }

    /// Sets the state of the home in `slot`, and whether its service runs
    /// as it starts or fails, and returns its status.
    fn set_state(
        &self,
        slot: &str,
        state: ServiceOnlyState,
    ) -> ServiceOnlyStatus {
        let mut slots = self.slots.lock().unwrap();
        let home = slots
            .iter_mut()
            .find(|s| s.name == slot)
            .and_then(|slot| slot.home.as_mut())
            .expect("Only called for occupied slots");
        home.status.service.running = state == ServiceOnlyState::Running;
        home.status.state = state;
        home.status.since = now_ms();
        home.status.clone()
    }
}

#[cfg(test)]
mod test {
    use std::{net::Ipv4Addr, path::Path};

    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        hostd_api::ProvisionRequest,
        ids::{ContainerId, DataDiskId, InstanceId},
        keys::{HostSecret, RootSecret},
    };
    use lexe_hex::hex;
    use secrecy::Secret;
    use tokio::sync::oneshot;

    use super::*;
    use crate::{
        containers::Containers,
        runner::FakeRunner,
        services::{self, ChildServices},
    };

    /// A runner with services `probe`, which writes what it gets into `out`,
    /// and `other`, which only runs.
    fn runner(out: &Path) -> Arc<Runner> {
        let commands = [
            ("probe".to_owned(), services::test::probe(out, false)),
            ("other".to_owned(), "exec sleep 60".to_owned()),
        ];
        let localhost = Ipv4Addr::LOCALHOST.into();
        let services = ChildServices::new(commands.into(), localhost).unwrap();
        Arc::new(Runner::Fake(FakeRunner::new(services).unwrap()))
    }

    /// Homes on `slots` of [`runner`]'s, which may run `services`.
    fn homes(
        out: &Path,
        slots: &[&str],
        services: &[&str],
    ) -> ServiceOnlyHomes {
        let slots = slots.iter().map(|s| s.to_string()).collect();
        let services = services.iter().map(|s| s.to_string()).collect();
        ServiceOnlyHomes::new(slots, services, runner(out))
    }

    fn host_secret(byte: u8) -> HostSecret {
        HostSecret::new(Secret::new([byte; 32]))
    }

    /// Home `n`'s request for `service`, with `config`.
    fn request(
        n: u8,
        service: &str,
        config: serde_json::Value,
        host_secret: &HostSecret,
    ) -> ServiceOnlyRequest {
        let service = ContainerService::new(service.to_owned(), config);
        let id = ServiceOnlyId::from_array([n; 16]);
        ServiceOnlyRequest::new(id, service.unwrap(), host_secret)
    }

    /// Home `n`'s request for `other`.
    fn home(n: u8) -> ServiceOnlyRequest {
        let config = serde_json::json!({ "model": "m" });
        request(n, "other", config, &host_secret(7))
    }

    /// What the fake runner stopped, in order.
    fn stopped(homes: &ServiceOnlyHomes) -> Vec<String> {
        match homes.runner.as_ref() {
            Runner::Fake(fake) => fake.stopped.lock().unwrap().clone(),
            Runner::Systemd(_) => unreachable!("Tests run fake hosts"),
        }
    }

    /// A home's service gets its secret, its config and its home's id, its
    /// slot, and no container address.
    #[tokio::test]
    async fn homes_get_their_secret_and_config_and_no_container() {
        let out = tempfile::tempdir().unwrap();
        let homes = homes(out.path(), &["service1"], &["probe"]);
        let config = serde_json::json!({ "model": "m" });
        let probe = request(1, "probe", config, &host_secret(7));
        let status = homes.provision(&probe).await.unwrap();
        assert_eq!(status.slot, "service1");
        assert_eq!(status.state, ServiceOnlyState::Running);
        assert_eq!(status.service.name, "probe");
        assert!(status.service.running);

        let (secret, config, env) = services::test::probed(out.path()).await;
        let expected = host_secret(7).derive_service_secret("probe");
        assert_eq!(secret, hex::encode(expected.expose_secret()));
        assert_eq!(config, r#"{"model":"m"}"#);
        let id = "01".repeat(16);
        assert_eq!(env[1..], ["service1", id.as_str()]);
        let got = homes.status(&ServiceOnlyId::from_array([1; 16])).await;
        assert_eq!(got.as_ref(), Some(&status));
        assert_eq!(homes.list().await, [status]);
    }

    /// A container's service and the same service of a home awake without
    /// its desktop get the same secret from the same host secret, though the
    /// home's request carries only the service's.
    #[tokio::test]
    async fn a_desktop_and_a_home_without_it_get_the_same_secret() {
        let root_secret = RootSecret::new(Secret::new([3; 32]));
        let host_secret = root_secret.derive_host_secret();

        let desktop_out = tempfile::tempdir().unwrap();
        let runner = runner(desktop_out.path());
        let containers = Containers::new(vec!["slot1".to_owned()], runner);
        let mut desktop = ProvisionRequest::new(
            ContainerId::from_array([1; 16]),
            InstanceId::from_array([2; 16]),
            DataDiskId::from_array([3; 16]),
            &root_secret,
        );
        let service = ContainerService::new(
            "probe".to_owned(),
            serde_json::json!({ "model": "m" }),
        );
        desktop.service = Some(service.unwrap());
        let (claimed, _) = oneshot::channel();
        containers.provision(&desktop, claimed).await.unwrap();
        let (desktop_secret, ..) =
            services::test::probed(desktop_out.path()).await;

        let home_out = tempfile::tempdir().unwrap();
        let homes = homes(home_out.path(), &["service1"], &["probe"]);
        let config = serde_json::json!({ "model": "m" });
        let home = request(4, "probe", config, &host_secret);
        homes.provision(&home).await.unwrap();
        let (home_secret, ..) = services::test::probed(home_out.path()).await;

        assert_eq!(home_secret, desktop_secret);
        let expected = host_secret.derive_service_secret("probe");
        assert_eq!(home_secret, hex::encode(expected.expose_secret()));
    }

    /// A home provisioned again is returned as it runs, without a restart,
    /// if the request asks for what it runs with; otherwise it is refused.
    #[tokio::test]
    async fn provision_is_idempotent_and_checks_the_request() {
        let out = tempfile::tempdir().unwrap();
        let homes = homes(out.path(), &["service1", "service2"], &["other"]);
        let first = homes.provision(&home(1)).await.unwrap();
        let again = homes.provision(&home(1)).await.unwrap();
        assert_eq!(again, first);
        assert_eq!(stopped(&homes), ["service service1"]);

        let other_config =
            request(1, "other", serde_json::Value::Null, &host_secret(7));
        let other_secret = request(
            1,
            "other",
            serde_json::json!({ "model": "m" }),
            &host_secret(8),
        );
        for other in [other_config, other_secret] {
            let err = homes.provision(&other).await.unwrap_err();
            assert!(matches!(err, ServiceOnlyError::Conflict(_)), "{err}");
        }
        assert_eq!(homes.list().await.len(), 1);
    }

    /// Each home gets a slot of its own, until none is free.
    #[tokio::test]
    async fn homes_get_their_own_slot() {
        let out = tempfile::tempdir().unwrap();
        let homes = homes(out.path(), &["service1", "service2"], &["other"]);
        homes.provision(&home(1)).await.unwrap();
        let second = homes.provision(&home(2)).await.unwrap();
        assert_eq!(second.slot, "service2");
        homes.check_key(home(2).id()).unwrap();

        let err = homes.check_key(home(3).id()).unwrap_err();
        assert!(matches!(err, ServiceOnlyError::NoFreeSlot), "{err}");
        let err = homes.provision(&home(3)).await.unwrap_err();
        assert!(matches!(err, ServiceOnlyError::NoFreeSlot), "{err}");
    }

    /// Only the services the host runs for homes without their desktop
    /// start.
    #[tokio::test]
    async fn unknown_services_are_refused() {
        let out = tempfile::tempdir().unwrap();
        let homes = homes(out.path(), &["service1"], &["other"]);
        for name in ["probe", "absent"] {
            let req =
                request(1, name, serde_json::Value::Null, &host_secret(7));
            let err = homes.provision(&req).await.unwrap_err();
            assert!(
                matches!(err, ServiceOnlyError::UnknownService(_)),
                "{err}"
            );
        }
        assert!(homes.list().await.is_empty());
    }

    /// Sleeping stops the service and frees the slot, and the home never
    /// comes back: neither a provision nor a key for it is taken.
    #[tokio::test]
    async fn slept_homes_never_come_back() {
        let out = tempfile::tempdir().unwrap();
        let homes = homes(out.path(), &["service1"], &["other"]);
        homes.provision(&home(1)).await.unwrap();
        let id = ServiceOnlyId::from_array([1; 16]);
        homes.sleep(&id).await.unwrap();
        assert_eq!(stopped(&homes), ["service service1", "service service1"]);
        assert!(homes.list().await.is_empty());
        assert_eq!(homes.status(&id).await, None);

        let err = homes.provision(&home(1)).await.unwrap_err();
        assert!(matches!(err, ServiceOnlyError::Slept(_)), "{err}");
        let err = homes.check_key(&id).unwrap_err();
        assert!(matches!(err, ServiceOnlyError::Slept(_)), "{err}");
        let err = homes.sleep(&id).await.unwrap_err();
        assert!(matches!(err, ServiceOnlyError::NotFound(_)), "{err}");

        // Its slot takes another home.
        let other = homes.provision(&home(2)).await.unwrap();
        assert_eq!(other.slot, "service1");
    }

    /// A start that fails leaves nothing running and shows why; the home
    /// starts again in its slot.
    #[tokio::test]
    async fn a_failed_start_shows_in_the_status() {
        let out = tempfile::tempdir().unwrap();
        // The runner has no service `ghost`.
        let homes = homes(out.path(), &["service1"], &["ghost"]);
        let ghost =
            request(1, "ghost", serde_json::Value::Null, &host_secret(7));
        let err = homes.provision(&ghost).await.unwrap_err();
        assert!(matches!(err, ServiceOnlyError::Failed(_)), "{err}");
        let status = homes.status(ghost.id()).await.unwrap();
        let ServiceOnlyState::Failed { message } = &status.state else {
            panic!("Not failed: {status:?}");
        };
        assert!(message.contains("No such service"), "{message}");
        assert!(!status.service.running);
        assert_eq!(stopped(&homes), ["service service1", "service service1"]);

        let err = homes.provision(&ghost).await.unwrap_err();
        assert!(matches!(err, ServiceOnlyError::Failed(_)), "{err}");
        assert_eq!(homes.list().await.len(), 1);
    }

    /// Once hostd shuts down, every home sleeps and nothing starts.
    #[tokio::test]
    async fn nothing_starts_once_shutting_down() {
        let out = tempfile::tempdir().unwrap();
        let homes = homes(out.path(), &["service1", "service2"], &["other"]);
        homes.provision(&home(1)).await.unwrap();
        homes.sleep_all().await;
        assert!(homes.list().await.is_empty());
        let err = homes.provision(&home(2)).await.unwrap_err();
        assert!(matches!(err, ServiceOnlyError::ShuttingDown), "{err}");
        let err = homes.check_key(&ServiceOnlyId::from_array([2; 16]));
        assert!(matches!(err, Err(ServiceOnlyError::ShuttingDown)));
    }
}
