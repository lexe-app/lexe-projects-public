//! A new password's check, as the user types it.

use lexe_bot_core::keys::validate_password;

use crate::view::{ErrorKind, ErrorView};

/// Whether `password` passes the rules for a new password: the verdict that
/// signing up, recovering and changing the password give. The email, if the
/// user gives one, counts against its strength. Quick enough to run on each
/// keystroke.
pub fn check_password(
    password: &str,
    email: Option<&str>,
) -> Result<(), ErrorView> {
    let inputs = email.into_iter().collect::<Vec<_>>();
    validate_password(password, &inputs)
        .map_err(|e| ErrorView::new(ErrorKind::Password, e.to_string()))
}
