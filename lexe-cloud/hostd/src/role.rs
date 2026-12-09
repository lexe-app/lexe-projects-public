//! What a host is for, until it reboots: a KMS host, which holds cached
//! keys, or a tenant host, which runs tenants. Never both, so that an escape
//! from a tenant's container never reaches a cached key, whatever the control
//! plane asks for. The first request that only one of them takes decides.
//!
//! On Azure the role is recorded in the vTPM's role register
//! (`lexe_cloud_core::role`), which the attestation's quote covers and only
//! a reboot resets: hostd extends it, at most once, before it acts as the
//! role, and a restarted hostd reads the role back from it. So restarting
//! hostd forgets no role, and a verifier sees which role a host took. With
//! `--platform none` there is no register, and the role lasts until hostd
//! restarts.

use std::sync::Arc;

use anyhow::{Context, ensure};
use lexe_cloud_core::{
    measure::Sha256Digest,
    role::{ROLE_PCR, RecordedRole, Role},
};
use tokio::sync::Mutex;

use crate::azure::AzureCvm;

/// This host's [`Role`], once one is decided.
#[derive(Default)]
pub struct HostRole {
    /// Where the role is recorded beyond hostd's memory, if anywhere.
    register: Option<Register>,
    held: Mutex<Held>,
}

#[derive(Default)]
enum Held {
    /// No role yet: the register reads zeros, or there is none.
    #[default]
    None,
    Role(Role),
    /// The register records neither role, or recording one failed: hostd
    /// takes neither until it restarts and reads the register again.
    Unrecorded,
}

/// A register that hostd can extend and never roll back.
pub enum Register {
    /// The vTPM's [`ROLE_PCR`].
    Tpm(Arc<AzureCvm>),
    #[cfg(test)]
    Test(Arc<test::TestRegister>),
}

/// Why the host refused a request that takes a role.
#[derive(Debug, thiserror::Error)]
pub enum RoleError {
    #[error(transparent)]
    Wrong(#[from] WrongRole),
    #[error(
        "This host's TPM records neither role, or recording one failed, so \
         it takes neither"
    )]
    Unrecorded,
}

/// A request the host's [`Role`] refuses: it is `0`.
#[derive(Debug, thiserror::Error)]
pub struct WrongRole(pub Role);

impl HostRole {
    /// The role `register` records, if any, which the host then holds.
    /// A register it can't read, or that records neither role, leaves the
    /// host taking neither.
    pub async fn start(register: Option<Register>) -> Self {
        let held = match &register {
            Some(register) => match register.read().await {
                Ok(value) => match RecordedRole::read(&value) {
                    RecordedRole::Unset => Held::None,
                    RecordedRole::Role(role) => {
                        let pcr = ROLE_PCR;
                        tracing::info!(?role, pcr, "The TPM records a role");
                        Held::Role(role)
                    }
                    RecordedRole::Other => {
                        tracing::error!(
                            "PCR {ROLE_PCR} reads {value}, neither role's \
                             value: this host takes neither"
                        );
                        Held::Unrecorded
                    }
                },
                Err(e) => {
                    tracing::error!(
                        "Failed to read PCR {ROLE_PCR}: {e:#}. This host \
                         takes neither role"
                    );
                    Held::Unrecorded
                }
            },
            None => Held::None,
        };
        Self {
            register,
            held: Mutex::new(held),
        }
    }

    /// Takes `role` until the host reboots, unless the host is the other or
    /// can't say which it is. With a register, `role` is held only once the
    /// register records it.
    pub async fn take(&self, role: Role) -> Result<(), RoleError> {
        let mut held = self.held.lock().await;
        match *held {
            Held::None => (),
            Held::Role(held) if held == role => return Ok(()),
            Held::Role(held) => return Err(WrongRole(held).into()),
            Held::Unrecorded => return Err(RoleError::Unrecorded),
        }

        // Recorded at most once by this hostd: a failure may have extended
        // the register all the same.
        if let Some(register) = &self.register
            && let Err(e) = register.record(role).await
        {
            tracing::error!("Failed to record the role {role:?}: {e:#}");
            *held = Held::Unrecorded;
            return Err(RoleError::Unrecorded);
        }
        match &self.register {
            Some(_) => tracing::info!(?role, pcr = ROLE_PCR, "Took a role"),
            None => tracing::info!(?role, "Took a role, until hostd restarts"),
        }
        *held = Held::Role(role);
        Ok(())
    }
}

impl Register {
    async fn read(&self) -> anyhow::Result<Sha256Digest> {
        match self {
            Self::Tpm(azure) => azure.read_role_register().await,
            #[cfg(test)]
            Self::Test(test) => test.read(),
        }
    }

    async fn extend(&self, digest: &Sha256Digest) -> anyhow::Result<()> {
        match self {
            Self::Tpm(azure) => azure.extend_role_register(digest).await,
            #[cfg(test)]
            Self::Test(test) => test.extend(digest),
        }
    }

    /// Extends the register with `role`'s digest, from zeros, and checks
    /// that it then reads `role`'s value.
    async fn record(&self, role: Role) -> anyhow::Result<()> {
        self.extend(&role.digest())
            .await
            .context("Failed to extend the register")?;
        let value = self
            .read()
            .await
            .context("Failed to read the register back")?;
        let recorded = RecordedRole::read(&value);
        ensure!(
            recorded == RecordedRole::Role(role),
            "PCR {ROLE_PCR} reads {value}, which records {recorded}"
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

    use lexe_byte_array::ByteArray;
    use lexe_sha256::sha256;

    use super::*;

    /// A register in memory, which fails as a TPM may.
    pub(crate) struct TestRegister {
        value: Mutex<Sha256Digest>,
        extensions: Mutex<usize>,
        fault: Option<Fault>,
    }

    #[derive(Copy, Clone)]
    enum Fault {
        /// Every read fails.
        Read,
        /// Every extension fails, and extends nothing.
        Extend,
        /// Every extension extends, then fails, as one that timed out after
        /// the TPM had done it.
        Extended,
        /// Another extends the register first: the read-back is wrong.
        Raced,
    }

    impl TestRegister {
        fn new(value: Sha256Digest, fault: Option<Fault>) -> Arc<Self> {
            Arc::new(Self {
                value: Mutex::new(value),
                extensions: Mutex::new(0),
                fault,
            })
        }

        pub(crate) fn read(&self) -> anyhow::Result<Sha256Digest> {
            ensure!(!matches!(self.fault, Some(Fault::Read)), "Read failed");
            Ok(*self.value.lock().unwrap())
        }

        pub(crate) fn extend(
            &self,
            digest: &Sha256Digest,
        ) -> anyhow::Result<()> {
            let mut value = self.value.lock().unwrap();
            let mut extend = |digest: &Sha256Digest| {
                let inputs = [value.as_slice(), digest.as_slice()];
                *value =
                    Sha256Digest::new(sha256::digest_many(&inputs).to_array());
                *self.extensions.lock().unwrap() += 1;
            };
            match self.fault {
                Some(Fault::Extend) => anyhow::bail!("Extend failed"),
                Some(Fault::Extended) => {
                    extend(digest);
                    anyhow::bail!("Extend timed out");
                }
                Some(Fault::Raced) => extend(&Sha256Digest::new([1; 32])),
                Some(Fault::Read) | None => (),
            }
            extend(digest);
            Ok(())
        }

        fn extensions(&self) -> usize {
            *self.extensions.lock().unwrap()
        }

        fn value(&self) -> Sha256Digest {
            *self.value.lock().unwrap()
        }
    }

    const ROLES: [(Role, Role); 2] = [
        (Role::KmsHost, Role::ContainerHost),
        (Role::ContainerHost, Role::KmsHost),
    ];

    async fn start(register: &Arc<TestRegister>) -> HostRole {
        HostRole::start(Some(Register::Test(register.clone()))).await
    }

    fn assert_wrong(result: Result<(), RoleError>, held: Role) {
        match result {
            Err(RoleError::Wrong(WrongRole(role))) => assert_eq!(role, held),
            other => panic!("{other:?}"),
        }
    }

    fn assert_unrecorded(result: Result<(), RoleError>) {
        assert!(matches!(result, Err(RoleError::Unrecorded)), "{result:?}");
    }

    #[tokio::test]
    async fn the_first_role_holds() {
        for (first, other) in ROLES {
            let role = HostRole::default();
            role.take(first).await.unwrap();
            role.take(first).await.unwrap();
            assert_wrong(role.take(other).await, first);
            role.take(first).await.unwrap();
        }
    }

    /// From zeros, the first role is recorded once, and the other refused.
    #[tokio::test]
    async fn records_the_first_role_once() {
        for (first, other) in ROLES {
            let register = TestRegister::new(Sha256Digest::new([0; 32]), None);
            let role = start(&register).await;
            role.take(first).await.unwrap();
            assert_eq!(register.value(), first.register_value());
            role.take(first).await.unwrap();
            assert_wrong(role.take(other).await, first);
            assert_eq!(register.extensions(), 1);
        }
    }

    /// A restarted hostd holds the role the register records.
    #[tokio::test]
    async fn a_start_reads_the_role_back() {
        for (first, other) in ROLES {
            let register = TestRegister::new(first.register_value(), None);
            let role = start(&register).await;
            assert_wrong(role.take(other).await, first);
            role.take(first).await.unwrap();
            assert_eq!(register.extensions(), 0);
        }
    }

    /// A register that reads neither zeros nor a role's value, or can't be
    /// read, takes neither role, and is never extended.
    #[tokio::test]
    async fn a_spoiled_register_takes_neither() {
        let other = Role::KmsHost.digest();
        let spoiled = TestRegister::new(other, None);
        let unreadable =
            TestRegister::new(Sha256Digest::new([0; 32]), Some(Fault::Read));
        for register in [spoiled, unreadable] {
            let role = start(&register).await;
            for (first, _) in ROLES {
                assert_unrecorded(role.take(first).await);
            }
            assert_eq!(register.extensions(), 0);
        }
    }

    /// A failed extension, or a wrong read-back, refuses the request and
    /// every later one, and leaves the register as the failure did: never
    /// extended again by this hostd. The next start reads it again.
    #[tokio::test]
    async fn a_failed_record_takes_neither_until_restart() {
        for fault in [Fault::Extend, Fault::Extended, Fault::Raced] {
            for (first, other) in ROLES {
                let zeros = Sha256Digest::new([0; 32]);
                let register = TestRegister::new(zeros, Some(fault));
                let role = start(&register).await;
                assert_unrecorded(role.take(first).await);
                let extended = register.extensions();
                assert_unrecorded(role.take(first).await);
                assert_unrecorded(role.take(other).await);
                assert_eq!(register.extensions(), extended);

                let restarted = start(&register).await;
                match fault {
                    // Nothing was recorded, so the role may be yet.
                    Fault::Extend => assert_eq!(register.value(), zeros),
                    // It was, so the restart holds it.
                    Fault::Extended =>
                        assert_wrong(restarted.take(other).await, first),
                    // Neither role's value.
                    Fault::Raced =>
                        assert_unrecorded(restarted.take(first).await),
                    Fault::Read => unreachable!(),
                }
            }
        }
    }
}
