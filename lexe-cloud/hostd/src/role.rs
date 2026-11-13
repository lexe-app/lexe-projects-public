//! What a hostd is for, until it restarts: a key host, which holds deposits
//! for the key service, or a tenant host, which runs tenants. Never both, so
//! that an escape from a tenant's container never reaches a deposit, whatever
//! the control plane asks for. The first request that only one of them takes
//! decides.

use std::sync::Mutex;

/// What a hostd is for.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Role {
    /// It has issued a deposit key, so it takes no tenant.
    KeyHost,
    /// It has issued a provision key or provisioned a tenant, so its key
    /// service takes and gives nothing.
    TenantHost,
}

/// This hostd's [`Role`], once one is decided.
#[derive(Default)]
pub struct HostRole(Mutex<Option<Role>>);

/// A request the host's [`Role`] refuses: it is `0`.
#[derive(Debug, thiserror::Error)]
pub struct WrongRole(pub Role);

impl HostRole {
    /// Takes `role` for the rest of this run, unless the host is the other.
    pub fn take(&self, role: Role) -> Result<(), WrongRole> {
        let mut held = self.0.lock().unwrap();
        match *held.get_or_insert(role) {
            held if held == role => Ok(()),
            held => Err(WrongRole(held)),
        }
    }
}

impl std::fmt::Display for WrongRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Role::KeyHost =>
                "This host holds deposits for the key service, so it takes \
                 no tenant until hostd restarts",
            Role::TenantHost =>
                "This host runs tenants, so its key service takes and gives \
                 nothing until hostd restarts",
        })
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_first_role_holds() {
        for (first, other) in [
            (Role::KeyHost, Role::TenantHost),
            (Role::TenantHost, Role::KeyHost),
        ] {
            let role = HostRole::default();
            role.take(first).unwrap();
            role.take(first).unwrap();
            assert_eq!(role.take(other).unwrap_err().0, first);
            role.take(first).unwrap();
        }
    }
}
