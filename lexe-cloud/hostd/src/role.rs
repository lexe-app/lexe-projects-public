//! One role per measured boot. PCR 8 keeps its original KMS/container
//! meaning. Container hosts also commit their mode and, on a desktop,
//! their first wake. Sleep and failed starts never undo admission.
//!
//! No journal is trusted on restart. Until the controller replays the
//! exact tuple committed in PCR 13, a restarted desktop opens nothing.

use std::sync::Arc;

use anyhow::ensure;
use lexe_cloud_core::{
    admission::{Admission, DesktopWake, MODE_PCR, Mode, WAKE_PCR},
    hostd_api::ProvisionRequest,
    ids::ContainerId,
    measure::Sha256Digest,
    provision::ProvisionKeyRequest,
    role::{ROLE_PCR, RecordedRole, Role},
};
use tokio::sync::Mutex;

use crate::azure::AzureCvm;

#[derive(Default)]
pub struct HostRole {
    register: Option<Register>,
    held: Mutex<Held>,
}

#[derive(Default, Clone, Copy)]
enum Held {
    #[default]
    Unset,
    Kms,
    ServiceOnly,
    Desktop(Reservation),
    /// Only with explicit `--platform none`, for existing developer hosts.
    Development,
    /// A failed or interrupted write, unreadable or inconsistent registers.
    Unrecorded,
}

#[derive(Clone, Copy)]
enum Reservation {
    Vacant,
    Replay(Sha256Digest),
    Bound(DesktopWake),
}

pub enum Register {
    Tpm(Arc<AzureCvm>),
    #[cfg(test)]
    Test(Arc<test::TestRegister>),
}

#[derive(Debug, thiserror::Error)]
pub enum RoleError {
    #[error(transparent)]
    Wrong(#[from] WrongRole),
    #[error("The host cannot establish its boot admission state")]
    Unrecorded,
    #[error("This boot has no matching admission for this request")]
    Conflict,
}

#[derive(Debug, thiserror::Error)]
pub struct WrongRole(pub Role);

impl HostRole {
    pub async fn start(register: Option<Register>) -> Self {
        let held = match &register {
            Some(register) => register.recover().await.unwrap_or_else(|e| {
                tracing::error!("Cannot recover boot admission: {e:#}");
                Held::Unrecorded
            }),
            None => Held::Unset,
        };
        Self {
            register,
            held: Mutex::new(held),
        }
    }

    pub async fn take_kms(&self) -> Result<(), RoleError> {
        let mut held = self.held.lock().await;
        match *held {
            Held::Unset => {
                self.record(
                    &mut held,
                    ROLE_PCR,
                    Role::KmsHost.digest(),
                    Role::KmsHost.register_value(),
                )
                .await?;
                *held = Held::Kms;
                Ok(())
            }
            Held::Kms => Ok(()),
            Held::Unrecorded => Err(RoleError::Unrecorded),
            _ => Err(WrongRole(Role::ContainerHost).into()),
        }
    }

    pub async fn admit(&self, admission: Admission) -> Result<(), RoleError> {
        let mut held = self.held.lock().await;
        match (*held, admission) {
            (Held::Unset, Admission::Mode(mode)) => {
                let role = Role::ContainerHost;
                self.record(
                    &mut held,
                    ROLE_PCR,
                    role.digest(),
                    role.register_value(),
                )
                .await?;
                self.record(
                    &mut held,
                    MODE_PCR,
                    mode.digest(),
                    mode.register_value(),
                )
                .await?;
                *held = match mode {
                    Mode::Desktop => Held::Desktop(Reservation::Vacant),
                    Mode::ServiceOnly => Held::ServiceOnly,
                };
            }
            (Held::Desktop(_), Admission::Mode(Mode::Desktop))
            | (Held::ServiceOnly, Admission::Mode(Mode::ServiceOnly)) => (),
            (Held::Desktop(reservation), Admission::Reserve(wake)) => {
                match reservation {
                    Reservation::Vacant =>
                        self.record(
                            &mut held,
                            WAKE_PCR,
                            wake.digest(),
                            wake.register_value(),
                        )
                        .await?,
                    Reservation::Replay(value)
                        if value == wake.register_value() =>
                        (),
                    Reservation::Bound(bound) if wake == bound => (),
                    _ => return Err(RoleError::Conflict),
                }
                *held = Held::Desktop(Reservation::Bound(wake));
            }
            (Held::Kms, _) => return Err(WrongRole(Role::KmsHost).into()),
            (Held::Unrecorded, _) => return Err(RoleError::Unrecorded),
            _ => return Err(RoleError::Conflict),
        }
        Ok(())
    }

    /// Poison before the first await. Even a cancelled request or a timeout
    /// after a successful extend must never permit a second extension.
    async fn record(
        &self,
        held: &mut Held,
        index: u8,
        digest: Sha256Digest,
        expected: Sha256Digest,
    ) -> Result<(), RoleError> {
        *held = Held::Unrecorded;
        if let Some(register) = &self.register
            && let Err(e) = register.record(index, digest, expected).await
        {
            tracing::error!("Cannot record PCR {index}: {e:#}");
            return Err(RoleError::Unrecorded);
        }
        Ok(())
    }

    /// Only the unmeasured development platform can run the old, direct
    /// protocol. Once it does, it too refuses KMS and cannot change modes.
    async fn container(&self) -> Result<Held, RoleError> {
        let mut held = self.held.lock().await;
        match *held {
            Held::Unset if self.register.is_none() => *held = Held::Development,
            Held::Kms => return Err(WrongRole(Role::KmsHost).into()),
            Held::Unrecorded => return Err(RoleError::Unrecorded),
            _ => (),
        }
        Ok(*held)
    }

    pub async fn service_only(&self) -> Result<(), RoleError> {
        match self.container().await? {
            Held::ServiceOnly | Held::Development => Ok(()),
            _ => Err(RoleError::Conflict),
        }
    }

    /// The sealed envelope names only the container. Its single-use key
    /// was issued for the whole tuple. The plaintext must also match.
    pub async fn desktop(
        &self,
        id: ContainerId,
    ) -> Result<Option<DesktopWake>, RoleError> {
        match self.container().await? {
            Held::Desktop(Reservation::Bound(wake))
                if wake.container_id == id =>
                Ok(Some(wake)),
            Held::Development => Ok(None),
            _ => Err(RoleError::Conflict),
        }
    }

    pub async fn key(
        &self,
        key: &ProvisionKeyRequest,
    ) -> Result<(), RoleError> {
        if let Some(wake) = self.desktop(key.container_id).await?
            && (wake.instance_id != key.instance_id
                || wake.data_disk_id != key.data_disk_id)
        {
            return Err(RoleError::Conflict);
        }
        Ok(())
    }

    pub async fn provision(
        &self,
        request: &ProvisionRequest,
    ) -> Result<(), RoleError> {
        if let Some(wake) = self.desktop(request.container_id).await?
            && (wake.instance_id != request.instance_id
                || wake.data_disk_id != request.data_disk_id
                || wake.owner != request.owner)
        {
            return Err(RoleError::Conflict);
        }
        Ok(())
    }
}

impl Register {
    async fn recover(&self) -> anyhow::Result<Held> {
        let role = RecordedRole::read(&self.read(ROLE_PCR).await?);
        let mode = self.read(MODE_PCR).await?;
        let wake = self.read(WAKE_PCR).await?;
        let zero = Sha256Digest::new([0; 32]);
        match role {
            RecordedRole::Unset if mode == zero && wake == zero =>
                Ok(Held::Unset),
            RecordedRole::Role(Role::KmsHost)
                if mode == zero && wake == zero =>
                Ok(Held::Kms),
            RecordedRole::Role(Role::ContainerHost)
                if mode == Mode::ServiceOnly.register_value()
                    && wake == zero =>
                Ok(Held::ServiceOnly),
            RecordedRole::Role(Role::ContainerHost)
                if mode == Mode::Desktop.register_value() =>
            {
                let reservation = if wake == zero {
                    Reservation::Vacant
                } else {
                    Reservation::Replay(wake)
                };
                Ok(Held::Desktop(reservation))
            }
            // In particular, PCR 8 alone could be a partial write or a
            // legacy container host. Neither can be adopted in place.
            _ => anyhow::bail!("Inconsistent role, mode or wake"),
        }
    }

    async fn read(&self, index: u8) -> anyhow::Result<Sha256Digest> {
        match self {
            Self::Tpm(azure) => azure.read_register(index).await,
            #[cfg(test)]
            Self::Test(test) => test.read(index),
        }
    }

    async fn record(
        &self,
        index: u8,
        digest: Sha256Digest,
        expected: Sha256Digest,
    ) -> anyhow::Result<()> {
        match self {
            Self::Tpm(azure) => azure.extend_register(index, &digest).await?,
            #[cfg(test)]
            Self::Test(test) => test.extend(index, &digest).await?,
        }
        ensure!(
            self.read(index).await? == expected,
            "Wrong PCR {index} after extension"
        );
        Ok(())
    }
}
impl std::fmt::Display for WrongRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Role::KmsHost =>
                "This host holds cached keys for the KMS, so it takes no \
                 container until it reboots",
            Role::ContainerHost =>
                "This host runs containers, so its KMS takes and gives nothing \
                 until it reboots",
        })
    }
}

#[cfg(test)]
pub(crate) mod test {
    use std::sync::Mutex;

    use futures_util::FutureExt;
    use lexe_byte_array::ByteArray;
    use lexe_cloud_core::{
        ids::{DataDiskId, InstanceId},
        keys::UserPk,
    };
    use lexe_sha256::sha256;

    use super::*;

    pub(crate) struct TestRegister {
        values: Mutex<[Sha256Digest; 15]>,
        fault: Option<(u8, Fault)>,
    }

    #[derive(Clone, Copy)]
    enum Fault {
        Read,
        Extend,
        Extended,
        Raced,
        Cancel,
    }

    impl TestRegister {
        fn new(fault: Option<(u8, Fault)>) -> Arc<Self> {
            Arc::new(Self {
                values: Mutex::new([Sha256Digest::new([0; 32]); 15]),
                fault,
            })
        }

        fn fault(&self, index: u8) -> Option<Fault> {
            self.fault.filter(|(n, _)| *n == index).map(|(_, f)| f)
        }

        pub(crate) fn read(&self, index: u8) -> anyhow::Result<Sha256Digest> {
            ensure!(
                !matches!(self.fault(index), Some(Fault::Read)),
                "Read failed"
            );
            Ok(self.values.lock().unwrap()[usize::from(index)])
        }

        pub(crate) async fn extend(
            &self,
            index: u8,
            digest: &Sha256Digest,
        ) -> anyhow::Result<()> {
            let fault = self.fault(index);
            ensure!(!matches!(fault, Some(Fault::Extend)), "Extend failed");
            {
                let value =
                    &mut self.values.lock().unwrap()[usize::from(index)];
                if matches!(fault, Some(Fault::Raced)) {
                    *value = Sha256Digest::new([9; 32]);
                }
                let inputs = [value.as_slice(), digest.as_slice()];
                *value =
                    Sha256Digest::new(sha256::digest_many(&inputs).to_array());
            }
            if matches!(fault, Some(Fault::Cancel)) {
                std::future::pending::<()>().await;
            }
            // Interrupt only at the injected command. Let competing requests
            // queue behind ordinary writes in the race test.
            if self.fault.is_none() {
                tokio::task::yield_now().await;
            }
            ensure!(!matches!(fault, Some(Fault::Extended)), "Lost reply");
            Ok(())
        }

        pub(crate) async fn start(self: &Arc<Self>) -> HostRole {
            HostRole::start(Some(Register::Test(self.clone()))).await
        }
    }

    pub(crate) fn registers() -> Arc<TestRegister> {
        TestRegister::new(None)
    }

    const DESKTOP: Admission = Admission::Mode(Mode::Desktop);
    const SERVICE: Admission = Admission::Mode(Mode::ServiceOnly);

    fn wake(n: u8) -> DesktopWake {
        DesktopWake {
            owner: UserPk::new([n; 32]),
            container_id: ContainerId::from_array([n; 16]),
            instance_id: InstanceId::from_array([n; 16]),
            data_disk_id: DataDiskId::from_array([n; 16]),
        }
    }

    async fn refuses_all(role: &HostRole) {
        assert!(role.take_kms().await.is_err());
        assert!(role.admit(SERVICE).await.is_err());
        assert!(role.admit(DESKTOP).await.is_err());
        assert!(role.admit(Admission::Reserve(wake(1))).await.is_err());
        assert!(role.service_only().await.is_err());
        assert!(role.desktop(wake(1).container_id).await.is_err());
    }

    #[tokio::test]
    async fn modes_are_exclusive_across_restarts() {
        for mode in [None, Some(DESKTOP), Some(SERVICE)] {
            let registers = registers();
            for _ in 0..2 {
                let role = registers.start().await;
                match mode {
                    Some(mode) => {
                        role.admit(mode).await.unwrap();
                        let other =
                            if mode == DESKTOP { SERVICE } else { DESKTOP };
                        assert!(role.admit(other).await.is_err());
                        assert!(role.take_kms().await.is_err());
                    }
                    None => {
                        role.take_kms().await.unwrap();
                        assert!(role.admit(SERVICE).await.is_err());
                        assert!(role.admit(DESKTOP).await.is_err());
                    }
                }
                assert_eq!(
                    role.service_only().await.is_ok(),
                    mode == Some(SERVICE)
                );
                assert!(role.desktop(wake(1).container_id).await.is_err());
                if mode != Some(DESKTOP) {
                    assert!(
                        role.admit(Admission::Reserve(wake(1))).await.is_err()
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn a_race_commits_only_one_mode_and_one_wake() {
        let registers = registers();
        let role = registers.start().await;
        assert!(role.service_only().await.is_err());
        assert!(role.desktop(wake(1).container_id).await.is_err());
        assert!(role.admit(Admission::Reserve(wake(1))).await.is_err());
        let (desktop, service, kms) = tokio::join!(biased;
            role.admit(DESKTOP), role.admit(SERVICE), role.take_kms());
        desktop.unwrap();
        assert!(service.is_err() && kms.is_err());
        let (one, two) = tokio::join!(
            role.admit(Admission::Reserve(wake(1))),
            role.admit(Admission::Reserve(wake(2))),
        );
        assert_ne!(one.is_ok(), two.is_ok());
        let bound = if one.is_ok() { wake(1) } else { wake(2) };
        assert_eq!(registers.read(WAKE_PCR).unwrap(), bound.register_value());
        role.admit(DESKTOP).await.unwrap();
        role.admit(Admission::Reserve(bound)).await.unwrap();
        let restarted = registers.start().await;
        assert!(restarted.desktop(bound.container_id).await.is_err());
        for other in [
            DesktopWake {
                owner: wake(3).owner,
                ..bound
            },
            DesktopWake {
                container_id: wake(3).container_id,
                ..bound
            },
            DesktopWake {
                instance_id: wake(3).instance_id,
                ..bound
            },
            DesktopWake {
                data_disk_id: wake(3).data_disk_id,
                ..bound
            },
        ] {
            for role in [&role, &restarted] {
                assert!(role.admit(Admission::Reserve(other)).await.is_err());
            }
        }
        restarted.admit(Admission::Reserve(bound)).await.unwrap();
        assert_eq!(
            restarted.desktop(bound.container_id).await.unwrap(),
            Some(bound)
        );
        assert_eq!(registers.read(WAKE_PCR).unwrap(), bound.register_value());
    }

    #[tokio::test]
    async fn inconsistent_or_partial_registers_are_never_adopted() {
        for n in [ROLE_PCR, MODE_PCR, WAKE_PCR] {
            let unreadable = TestRegister::new(Some((n, Fault::Read)));
            refuses_all(&unreadable.start().await).await;
            let unknown = registers();
            unknown.values.lock().unwrap()[usize::from(n)] =
                Sha256Digest::new([1; 32]);
            refuses_all(&unknown.start().await).await;
        }
        let legacy = registers();
        legacy.values.lock().unwrap()[usize::from(ROLE_PCR)] =
            Role::ContainerHost.register_value();
        refuses_all(&legacy.start().await).await;
        let service = registers();
        service.start().await.admit(SERVICE).await.unwrap();
        service.values.lock().unwrap()[usize::from(WAKE_PCR)] =
            wake(1).register_value();
        refuses_all(&service.start().await).await;
    }

    #[tokio::test]
    async fn poison_before_writing_and_recover_only_from_the_registers() {
        for n in [ROLE_PCR, MODE_PCR, WAKE_PCR] {
            for fault in
                [Fault::Extend, Fault::Extended, Fault::Raced, Fault::Cancel]
            {
                let registers = TestRegister::new(Some((n, fault)));
                let role = registers.start().await;
                let request = if n == WAKE_PCR {
                    role.admit(DESKTOP).await.unwrap();
                    Admission::Reserve(wake(1))
                } else {
                    DESKTOP
                };
                if matches!(fault, Fault::Cancel) {
                    assert!(role.admit(request).now_or_never().is_none());
                } else {
                    assert!(role.admit(request).await.is_err());
                }
                refuses_all(&role).await;
                let next = registers.start().await;
                match (n, fault) {
                    (ROLE_PCR, Fault::Extend) =>
                        assert!(next.take_kms().await.is_err()),
                    (WAKE_PCR, Fault::Extend) =>
                        next.admit(DESKTOP).await.unwrap(),
                    (MODE_PCR | WAKE_PCR, Fault::Extended | Fault::Cancel) =>
                        next.admit(request).await.unwrap(),
                    (WAKE_PCR, Fault::Raced) =>
                        assert!(next.admit(request).await.is_err()),
                    _ => refuses_all(&next).await,
                }
            }
        }
    }
}
