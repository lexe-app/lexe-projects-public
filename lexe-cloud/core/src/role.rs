//! A host's role: a key host, which holds deposits for the key service, or a
//! tenant host, which runs tenants. A host is never both, so that an escape
//! from a tenant's container never reaches a deposit.

/// What a host is for.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Role {
    /// It has issued a deposit key, so it takes no tenant.
    KeyHost,
    /// It has issued a provision key or provisioned a tenant, so its key
    /// service takes and gives nothing.
    TenantHost,
}
