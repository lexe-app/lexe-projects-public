//! The host's tenant slots and the tenants in them. A slot is a container
//! the host declares (`lexe-cloud.tenantSlots`); provisioning puts a tenant
//! in a free one, with its tenant service if it asks for one. Nothing
//! outlives hostd: it starts with every slot empty, and sleeps every tenant
//! when it stops.

use std::{
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use lexe_cloud_core::{
    hostd_api::{ProvisionRequest, ServiceStatus, TenantState, TenantStatus},
    ids::{DataDiskId, InstanceId, TenantId},
    provision::{DataDiskState, ProvisionKeyRequest},
};

use crate::{
    runner::{self, Runner},
    services::ServiceStart,
};

pub struct Tenants {
    runner: Runner,
    /// Every slot, with its tenant.
    slots: Mutex<Vec<Slot>>,
    /// Serializes provisioning and sleeping, which pick slots and disks.
    ops: tokio::sync::Mutex<()>,
}

/// Why a tenant did not provision or sleep.
#[derive(Debug, thiserror::Error)]
pub enum TenantError {
    #[error("Wrong root secret: the data disk does not open with it")]
    WrongRootSecret,
    #[error("No tenant {0} on this host")]
    NotFound(TenantId),
    /// The request does not fit the host's tenants or attached disks.
    #[error("{0}")]
    Conflict(String),
    #[error("No free tenant slot on this host")]
    NoFreeSlot,
    #[error("This host has no tenant service {0}")]
    UnknownService(String),
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

struct Slot {
    name: String,
    tenant: Option<TenantStatus>,
}

/// What a provision request gets in [`find_slot`].
enum Claim {
    /// The tenant runs already.
    Running(TenantStatus),
    /// This slot, now provisioning the tenant.
    Slot(String),
}

impl Tenants {
    pub fn new(slots: Vec<String>, runner: Runner) -> Self {
        let slots = slots
            .into_iter()
            .map(|name| Slot { name, tenant: None })
            .collect();
        Self {
            runner,
            slots: Mutex::new(slots),
            ops: tokio::sync::Mutex::new(()),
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
        self.runner.reset(&names).await
    }

    /// Starts `req`'s tenant in a free slot, or returns it if it runs
    /// already.
    pub async fn provision(
        &self,
        req: &ProvisionRequest,
    ) -> Result<TenantStatus, TenantError> {
        if let Some(service) = &req.service
            && !self.runner.has_service(service.name())
        {
            return Err(TenantError::UnknownService(service.name().to_owned()));
        }
        let _ops = self.ops.lock().await;
        let tenant_id = &req.tenant_id;
        let slot = match self.claim_slot(req)? {
            Claim::Running(status) => {
                self.runner.check_key(req).await?;
                return Ok(status);
            }
            Claim::Slot(slot) => slot,
        };

        // The slot may still hold a failed tenant's service, container and
        // volumes.
        tracing::info!("Provisioning tenant {tenant_id} in {slot}");
        let result = match self.runner.stop(&slot).await {
            Ok(()) => self.start(&slot, req).await,
            Err(e) => Err(e.into()),
        };
        let Err(err) = result else {
            tracing::info!("Tenant {tenant_id} runs in {slot}");
            return Ok(self.set_state(&slot, TenantState::Running));
        };

        // Stop whatever started, so that no key outlives the attempt. A
        // refused request frees the slot; a failed one keeps it, to show why.
        tracing::warn!("Tenant {tenant_id} failed to start: {err:#}");
        let stopped = self.runner.stop(&slot).await;
        self.set_service_running(&slot, false);
        let message = match (&err, stopped) {
            (TenantError::Failed(_), Ok(())) => Some(format!("{err:#}")),
            (_, Ok(())) => None,
            (_, Err(stop_err)) =>
                Some(format!("{err:#}, then failed to stop: {stop_err:#}")),
        };
        match message {
            Some(message) => {
                self.set_state(&slot, TenantState::Failed { message });
            }
            None => self.free(&slot),
        }
        Err(err)
    }

    /// Starts `req`'s service in `slot`, if it has one, then opens its
    /// volumes and starts its container.
    async fn start(
        &self,
        slot: &str,
        req: &ProvisionRequest,
    ) -> Result<(), TenantError> {
        if let Some(service) = &req.service {
            let secret = req.host_secret.derive_service_secret(service.name());
            let start = ServiceStart {
                slot,
                tenant_id: &req.tenant_id,
                service,
                secret,
            };
            self.runner.start_service(start).await?;
            self.set_service_running(slot, true);
        }
        self.runner.start(slot, req).await
    }

    /// What provisioning `req`'s ids would do with their data disk, or why
    /// it would refuse them, before it opens anything.
    pub async fn data_disk(
        &self,
        req: &ProvisionKeyRequest,
    ) -> Result<DataDiskState, TenantError> {
        let _ops = self.ops.lock().await;
        let claim = find_slot(
            &self.slots.lock().unwrap(),
            &req.tenant_id,
            &req.instance_id,
            &req.data_disk_id,
        )?;
        let data_disk = self.runner.data_disk(&req.data_disk_id).await?;
        match (claim, data_disk) {
            (Claim::Running(_), DataDiskState::Blank) =>
                Err(runner::detached(&req.data_disk_id)),
            (_, data_disk) => Ok(data_disk),
        }
    }

    /// Stops a tenant and closes its volumes, which frees its slot.
    pub async fn sleep(&self, tenant_id: &TenantId) -> Result<(), TenantError> {
        let _ops = self.ops.lock().await;
        let slot = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .find(|slot| slot.has(tenant_id))
            .map(|slot| slot.name.clone())
            .ok_or(TenantError::NotFound(*tenant_id))?;

        if let Err(e) = self.runner.stop(&slot).await {
            let message = format!("Failed to sleep: {e:#}");
            self.set_state(&slot, TenantState::Failed { message });
            return Err(e.into());
        }
        tracing::info!("Tenant {tenant_id} sleeps");
        self.free(&slot);
        Ok(())
    }

    /// Sleeps every tenant, for shutdown.
    pub async fn sleep_all(&self) {
        let tenant_ids = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .filter_map(|slot| slot.tenant.as_ref().map(|t| t.tenant_id))
            .collect::<Vec<_>>();
        for tenant_id in tenant_ids {
            if let Err(e) = self.sleep(&tenant_id).await {
                tracing::error!("Tenant {tenant_id} did not sleep: {e:#}");
            }
        }
    }

    /// Holds the lock that provisioning takes, as a long provision does.
    #[cfg(test)]
    pub(crate) async fn hold_ops(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.ops.lock().await
    }

    /// Every tenant on the host, with whether its service runs. A running
    /// tenant whose container has stopped is marked failed.
    pub async fn list(&self) -> Vec<TenantStatus> {
        let mut tenants = self
            .slots
            .lock()
            .unwrap()
            .iter()
            .filter_map(|slot| slot.tenant.clone())
            .collect::<Vec<_>>();

        for tenant in &mut tenants {
            if tenant.state == TenantState::Running {
                self.check_container(tenant).await;
            }
            if let Some(service) = &mut tenant.service {
                let slot = &tenant.slot;
                match self.runner.service_running(slot, &service.name).await {
                    Ok(running) => service.running = running,
                    Err(e) => tracing::warn!(
                        "Failed to check the service in {slot}: {e:#}"
                    ),
                }
            }
        }
        tenants
    }

    /// Marks `running` failed if its container has stopped.
    async fn check_container(&self, running: &mut TenantStatus) {
        let slot = &running.slot;
        match self.runner.is_running(slot).await {
            Ok(true) => (),
            Ok(false) => {
                let failed = TenantState::Failed {
                    message: "Container stopped".to_owned(),
                };
                if let Some(updated) = self.fail_running(running, failed) {
                    *running = updated;
                }
            }
            Err(e) =>
                tracing::warn!("Failed to check the container in {slot}: {e:#}"),
        }
    }

    /// Marks the slot `req`'s tenant gets as provisioning, unless the tenant
    /// runs already.
    fn claim_slot(&self, req: &ProvisionRequest) -> Result<Claim, TenantError> {
        let mut slots = self.slots.lock().unwrap();
        let claim = find_slot(
            &slots,
            &req.tenant_id,
            &req.instance_id,
            &req.data_disk_id,
        )?;
        if let Claim::Slot(name) = &claim {
            let slot = slots
                .iter_mut()
                .find(|slot| slot.name == *name)
                .expect("find_slot found it");
            let service = req.service.as_ref().map(|service| ServiceStatus {
                name: service.name().to_owned(),
                running: false,
            });
            slot.tenant = Some(TenantStatus {
                tenant_id: req.tenant_id,
                instance_id: req.instance_id,
                data_disk_id: req.data_disk_id,
                slot: name.clone(),
                service,
                state: TenantState::Provisioning,
                since: now_ms(),
            });
        }
        Ok(claim)
    }

    /// Sets the state of the tenant in `slot` and returns it.
    fn set_state(&self, slot: &str, state: TenantState) -> TenantStatus {
        let mut slots = self.slots.lock().unwrap();
        let tenant = slots
            .iter_mut()
            .find(|s| s.name == slot)
            .and_then(|s| s.tenant.as_mut())
            .expect("Only called for occupied slots");
        tenant.state = state;
        tenant.since = now_ms();
        tenant.clone()
    }

    /// Records whether the service of the tenant in `slot` runs.
    fn set_service_running(&self, slot: &str, running: bool) {
        let mut slots = self.slots.lock().unwrap();
        let service = slots
            .iter_mut()
            .find(|s| s.name == slot)
            .and_then(|s| s.tenant.as_mut())
            .and_then(|tenant| tenant.service.as_mut());
        if let Some(service) = service {
            service.running = running;
        }
    }

    /// Sets the state of `running`, if it still runs in its slot.
    fn fail_running(
        &self,
        running: &TenantStatus,
        state: TenantState,
    ) -> Option<TenantStatus> {
        let mut slots = self.slots.lock().unwrap();
        let tenant = slots
            .iter_mut()
            .filter_map(|slot| slot.tenant.as_mut())
            .find(|t| *t == running)?;
        tenant.state = state;
        tenant.since = now_ms();
        Some(tenant.clone())
    }

    fn free(&self, slot: &str) {
        let mut slots = self.slots.lock().unwrap();
        if let Some(slot) = slots.iter_mut().find(|s| s.name == slot) {
            slot.tenant = None;
        }
    }
}

impl Slot {
    fn has(&self, tenant_id: &TenantId) -> bool {
        self.tenant
            .as_ref()
            .is_some_and(|t| t.tenant_id == *tenant_id)
    }
}

/// The slot a tenant with these ids gets: its own, where it runs or failed,
/// or else a free one. Refuses ids another tenant here uses, and a tenant
/// here with other ids.
fn find_slot(
    slots: &[Slot],
    tenant_id: &TenantId,
    instance_id: &InstanceId,
    data_disk_id: &DataDiskId,
) -> Result<Claim, TenantError> {
    let mut failed = None;
    for slot in slots {
        let Some(tenant) = &slot.tenant else { continue };
        let same_instance = tenant.instance_id == *instance_id;
        let same_disk = tenant.data_disk_id == *data_disk_id;
        if tenant.tenant_id != *tenant_id {
            if same_instance || same_disk {
                return Err(TenantError::Conflict(format!(
                    "Tenant {} uses this instance or data disk",
                    tenant.tenant_id
                )));
            }
            continue;
        }

        if !(same_instance && same_disk) {
            return Err(TenantError::Conflict(format!(
                "Tenant {tenant_id} is here with another instance or data \
                 disk; sleep it first",
            )));
        }
        if tenant.state == TenantState::Running {
            return Ok(Claim::Running(tenant.clone()));
        }
        // It failed, so it starts again where it was.
        failed = Some(slot);
    }

    failed
        .or_else(|| slots.iter().find(|slot| slot.tenant.is_none()))
        .map(|slot| Claim::Slot(slot.name.clone()))
        .ok_or(TenantError::NoFreeSlot)
}

fn now_ms() -> u64 {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
    since_epoch.map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod test {
    use std::{net::Ipv4Addr, path::Path};

    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        hostd_api::TenantService,
        ids::{DataDiskId, InstanceId},
        keys::RootSecret,
    };
    use secrecy::{ExposeSecret, Secret};

    use super::*;
    use crate::{
        runner::FakeRunner,
        services::{self, ChildServices},
    };

    fn tenants(slots: &[&str]) -> Tenants {
        let slots = slots.iter().map(|s| s.to_string()).collect();
        Tenants::new(slots, Runner::Fake(FakeRunner::default()))
    }

    /// A host with one slot and one service, `probe`, which writes what it
    /// gets into `out`.
    fn tenants_with_probe(out: &Path) -> Tenants {
        let commands =
            [("probe".to_owned(), services::test::probe(out, false))];
        let localhost = Ipv4Addr::LOCALHOST.into();
        let services = ChildServices::new(commands.into(), localhost).unwrap();
        let runner = Runner::Fake(FakeRunner::new(services));
        Tenants::new(vec!["slot1".to_owned()], runner)
    }

    /// `req`, with service `name`.
    fn with_service(req: ProvisionRequest, name: &str) -> ProvisionRequest {
        let service =
            TenantService::new(name.to_owned(), serde_json::Value::Null);
        ProvisionRequest {
            service: Some(service.unwrap()),
            ..req
        }
    }

    /// What stopped in the fake host's slots, in order.
    fn stopped(tenants: &Tenants) -> Vec<String> {
        let Runner::Fake(fake) = &tenants.runner else {
            unreachable!("A fake host");
        };
        std::mem::take(&mut fake.stopped.lock().unwrap())
    }

    /// Tenant `n`'s request, with its own instance and data disk.
    fn request(n: u8, root_secret: u8) -> ProvisionRequest {
        ProvisionRequest::new(
            TenantId::from_array([n; 16]),
            InstanceId::from_array([n; 16]),
            DataDiskId::from_array([n; 16]),
            &RootSecret::new(Secret::new([root_secret; 32])),
        )
    }

    #[tokio::test]
    async fn provision_is_idempotent_and_checks_the_root_secret() {
        let tenants = tenants(&["slot1", "slot2"]);
        let status = tenants.provision(&request(1, 1)).await.unwrap();
        assert_eq!(status.slot, "slot1");
        assert_eq!(status.state, TenantState::Running);

        let again = tenants.provision(&request(1, 1)).await.unwrap();
        assert_eq!(again, status);
        let err = tenants.provision(&request(1, 2)).await.unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
        assert_eq!(tenants.list().await, [status]);
    }

    #[tokio::test]
    async fn tenants_get_their_own_slot_and_disk() {
        let tenants = tenants(&["slot1", "slot2"]);
        tenants.provision(&request(1, 1)).await.unwrap();

        // Another tenant on the first one's data disk.
        let mut req = request(2, 2);
        req.data_disk_id = DataDiskId::from_array([1; 16]);
        let err = tenants.provision(&req).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        // The first one with another instance.
        let mut req = request(1, 1);
        req.instance_id = InstanceId::from_array([9; 16]);
        let err = tenants.provision(&req).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");

        let second = tenants.provision(&request(2, 2)).await.unwrap();
        assert_eq!(second.slot, "slot2");
        let err = tenants.provision(&request(3, 3)).await.unwrap_err();
        assert!(matches!(err, TenantError::NoFreeSlot), "{err}");
    }

    #[tokio::test]
    async fn a_disk_expected_to_exist_is_never_made() {
        let tenants = tenants(&["slot1"]);
        let mut req = request(1, 1);
        req.expect_existing = true;
        let err = tenants.provision(&req).await.unwrap_err();
        assert!(matches!(err, TenantError::Conflict(_)), "{err}");
        assert_eq!(tenants.list().await, []);

        // Once made, it is found.
        req.expect_existing = false;
        tenants.provision(&req).await.unwrap();
        tenants.sleep(&req.tenant_id).await.unwrap();
        req.expect_existing = true;
        tenants.provision(&req).await.unwrap();
    }

    #[tokio::test]
    async fn sleep_frees_the_slot_and_wake_needs_the_same_secret() {
        let tenants = tenants(&["slot1"]);
        tenants.provision(&request(1, 1)).await.unwrap();
        let tenant_id = TenantId::from_array([1; 16]);
        tenants.sleep(&tenant_id).await.unwrap();
        assert_eq!(tenants.list().await, []);
        let err = tenants.sleep(&tenant_id).await.unwrap_err();
        assert!(matches!(err, TenantError::NotFound(_)), "{err}");

        // A wrong root secret leaves the slot free.
        let err = tenants.provision(&request(1, 2)).await.unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
        assert_eq!(tenants.list().await, []);
        let status = tenants.provision(&request(1, 1)).await.unwrap();
        assert_eq!(status.state, TenantState::Running);

        tenants.sleep_all().await;
        assert_eq!(tenants.list().await, []);
    }

    /// A tenant's service starts with it, with the secret its host secret
    /// derives for it, and stops before its container as it sleeps.
    #[tokio::test]
    async fn services_start_with_their_tenant_and_stop_first() {
        let out = tempfile::tempdir().unwrap();
        let tenants = tenants_with_probe(out.path());
        let req = with_service(request(1, 1), "probe");
        let status = tenants.provision(&req).await.unwrap();
        let running = ServiceStatus {
            name: "probe".to_owned(),
            running: true,
        };
        assert_eq!(status.service, Some(running.clone()));

        let (secret, _, env) = services::test::probed(out.path()).await;
        let expected = req.host_secret.derive_service_secret("probe");
        assert_eq!(secret, lexe_hex::hex::encode(expected.expose_secret()));
        assert_eq!(env[1..3], ["slot1", &req.tenant_id.to_string()]);
        assert_eq!(tenants.list().await[0].service, Some(running));

        // Provisioning stopped whatever the slot held first.
        assert_eq!(stopped(&tenants), ["service slot1", "container slot1"]);
        tenants.sleep(&req.tenant_id).await.unwrap();
        assert_eq!(stopped(&tenants), ["service slot1", "container slot1"]);
    }

    /// A tenant that fails to start stops its service, which started first.
    #[tokio::test]
    async fn a_failed_tenant_stops_its_service() {
        let out = tempfile::tempdir().unwrap();
        let tenants = tenants_with_probe(out.path());
        tenants.provision(&request(1, 1)).await.unwrap();
        tenants.sleep(&TenantId::from_array([1; 16])).await.unwrap();
        stopped(&tenants);

        let req = with_service(request(1, 2), "probe");
        let err = tenants.provision(&req).await.unwrap_err();
        assert!(matches!(err, TenantError::WrongRootSecret), "{err}");
        let stops = ["service slot1", "container slot1"];
        assert_eq!(stopped(&tenants), [stops, stops].concat());
    }

    /// A service the host doesn't have is refused before anything starts.
    #[tokio::test]
    async fn unknown_services_are_refused() {
        let out = tempfile::tempdir().unwrap();
        let tenants = tenants_with_probe(out.path());
        let req = with_service(request(1, 1), "other");
        let err = tenants.provision(&req).await.unwrap_err();
        assert!(matches!(err, TenantError::UnknownService(_)), "{err}");
        assert_eq!(tenants.list().await, []);
        assert_eq!(stopped(&tenants), Vec::<String>::new());
    }
}
