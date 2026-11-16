//! An email's check on the device, before anything is sent. lexe.bot's
//! check is the full one, and it normalizes the address.

use crate::view::{ErrorKind, ErrorView};

/// `email` trimmed, if it looks like an address: a local part, `@` and a
/// domain of two labels or more, with no space. An error of `kind`
/// otherwise, as for the field it was typed in.
pub(crate) fn check_email(
    email: &str,
    kind: ErrorKind,
) -> Result<String, ErrorView> {
    let email = email.trim();
    let valid = !email.contains(char::is_whitespace)
        && email.split_once('@').is_some_and(|(local, domain)| {
            let mut labels = domain.split('.');
            !local.is_empty()
                && labels.clone().count() >= 2
                && labels.all(|label| !label.is_empty() && !label.contains('@'))
        });
    match valid {
        true => Ok(email.to_owned()),
        false => {
            let message = "That doesn't look like an email address";
            Err(ErrorView::new(kind, message))
        }
    }
}
