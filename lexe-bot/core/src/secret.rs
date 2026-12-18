//! A user's secrets, which their cloud home keeps in its vault for the agent
//! to use by name (SPEC section 14): the rules that a secret's name, value,
//! uses and sites keep, which a client checks before it sends one, and its
//! home checks again.

use serde::{Deserialize, Serialize};

use crate::log::SecretUse;

/// The most secrets a home keeps.
pub const MAX_SECRETS: usize = 50;
/// The most characters of a name.
pub const MAX_NAME_CHARS: usize = 40;
/// The fewest characters of a value.
pub const MIN_VALUE_CHARS: usize = 8;
/// The most characters of a value.
pub const MAX_VALUE_CHARS: usize = 4096;
/// The most sites a secret names.
pub const MAX_SITES: usize = 10;
/// The most characters of a site, as DNS allows.
pub const MAX_SITE_CHARS: usize = 253;

/// Why a secret can't be kept, in words for the user.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Refusal {
    /// The part of the secret it is about, if one.
    pub field: Option<SecretField>,
    pub why: String,
}

/// A part of a secret, as a form shows it.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SecretField {
    Name,
    Value,
    Uses,
    Sites,
    /// A part this version doesn't know.
    #[serde(other)]
    Unknown,
}

impl Refusal {
    /// A refusal about `field`.
    pub fn of(field: SecretField, why: impl Into<String>) -> Self {
        Self {
            field: Some(field),
            why: why.into(),
        }
    }

    /// A refusal about no one part.
    pub fn whole(why: impl Into<String>) -> Self {
        Self {
            field: None,
            why: why.into(),
        }
    }
}

/// Refuses a secret named `name`, of `value`, for `uses`, with `sites`,
/// unless each keeps its rules.
pub fn check(
    name: &str,
    value: &str,
    uses: &[SecretUse],
    sites: &[String],
) -> Result<(), Refusal> {
    check_name(name).map_err(|why| Refusal::of(SecretField::Name, why))?;
    check_value(value).map_err(|why| Refusal::of(SecretField::Value, why))?;
    check_uses(uses, sites)
}

/// Refuses `name` unless it is 1 to [`MAX_NAME_CHARS`] lowercase letters,
/// digits and hyphens, a letter first, so that it is also an environment
/// variable's name ([`env_name`]).
pub fn check_name(name: &str) -> Result<(), String> {
    let first = name.chars().next();
    let allowed = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '-');
    let good = first.is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= MAX_NAME_CHARS
        && name.chars().all(allowed);
    match good {
        true => Ok(()),
        false => Err(format!(
            "A name is 1 to {MAX_NAME_CHARS} lowercase letters, digits and \
             hyphens, starting with a letter, such as stripe-key"
        )),
    }
}

/// Refuses `value` unless it is [`MIN_VALUE_CHARS`] to [`MAX_VALUE_CHARS`]
/// characters without a NUL. The words never hold any of it.
pub fn check_value(value: &str) -> Result<(), String> {
    let chars = value.chars().count();
    if !(MIN_VALUE_CHARS..=MAX_VALUE_CHARS).contains(&chars) {
        return Err(format!(
            "A value is {MIN_VALUE_CHARS} to {MAX_VALUE_CHARS} characters"
        ));
    }
    if value.contains('\0') {
        return Err("A value can't hold a NUL character".to_owned());
    }
    Ok(())
}

/// Refuses `uses` unless there is at least one, each known, and `sites`
/// unless a use only on them ([`SecretUse::has_sites`]) has 1 to
/// [`MAX_SITES`] of them, each [`check_site`]'s, and no other use has any.
pub fn check_uses(uses: &[SecretUse], sites: &[String]) -> Result<(), Refusal> {
    let refuse = |field, why: &str| Err(Refusal::of(field, why));
    if uses.is_empty() {
        return refuse(SecretField::Uses, "Choose at least one use");
    }
    if uses.contains(&SecretUse::Unknown) {
        return refuse(SecretField::Uses, "This home doesn't support that use");
    }
    match (uses.iter().any(|used| used.has_sites()), sites.len()) {
        (true, 1..=MAX_SITES) => (),
        (true, _) => {
            let why = format!("Name 1 to {MAX_SITES} sites, one per line");
            return refuse(SecretField::Sites, &why);
        }
        (false, 0) => (),
        (false, _) => {
            let why = "Sites are only for requests and pages";
            return refuse(SecretField::Sites, why);
        }
    }
    for site in sites {
        check_site(site).map_err(|why| Refusal::of(SecretField::Sites, why))?;
    }
    Ok(())
}

/// Refuses `site` unless it is a domain name in lowercase, with a dot, and
/// at most [`MAX_SITE_CHARS`] characters: no port and no IP address. Each
/// label is 1 to 63 letters, digits and hyphens, neither starting nor
/// ending with a hyphen, and the last starts with a letter, so that no URL
/// reads the name as an IPv4 address, as `127.1` reads.
pub fn check_site(site: &str) -> Result<(), String> {
    let label = |label: &str| {
        let allowed = |c: char| matches!(c, 'a'..='z' | '0'..='9' | '-');
        (1..=63).contains(&label.len())
            && label.chars().all(allowed)
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    let last = site.rsplit('.').next().unwrap_or_default();
    let good = site.len() <= MAX_SITE_CHARS
        && site.contains('.')
        && site.split('.').all(label)
        && last.starts_with(|c: char| c.is_ascii_lowercase());
    match good {
        true => Ok(()),
        false => Err(format!(
            "{site} isn't a site's domain name, such as api.example.com, in \
             lowercase, without a port"
        )),
    }
}

/// The environment variable that holds secret `name` in a command's
/// environment: `stripe-key` is `STRIPE_KEY`.
pub fn env_name(name: &str) -> String {
    name.to_ascii_uppercase().replace('-', "_")
}

#[cfg(test)]
mod test {
    use super::*;

    fn sites(sites: &[&str]) -> Vec<String> {
        sites.iter().map(|site| site.to_string()).collect()
    }

    #[test]
    fn a_name_is_short_lowercase_and_starts_with_a_letter() {
        let good = ["stripe-key", "a", "k8s-token-2", &"a".repeat(40)];
        for name in good {
            assert_eq!(check_name(name), Ok(()), "{name}");
        }
        let long = "a".repeat(41);
        let bad = ["", "Stripe", "2fa", "-key", "my_key", "a key", "é", &long];
        for name in bad {
            assert!(check_name(name).is_err(), "{name}");
        }
        assert_eq!(env_name("stripe-key"), "STRIPE_KEY");
    }

    #[test]
    fn a_value_is_8_to_4096_characters_without_a_nul() {
        for value in ["12345678", "pässwörd", &"x".repeat(4096)] {
            assert_eq!(check_value(value), Ok(()));
        }
        let why = |value: &str| check_value(value).unwrap_err();
        assert_eq!(why("1234567"), "A value is 8 to 4096 characters");
        assert_eq!(why(&"x".repeat(4097)), "A value is 8 to 4096 characters");
        assert_eq!(why("1234\x005678"), "A value can't hold a NUL character");
    }

    #[test]
    fn a_site_is_a_domain_name() {
        let long = format!("{}com", "a.".repeat(124));
        assert_eq!(long.len(), 251);
        let good = ["api.stripe.com", "a.io", "x-1.example.co.uk", &long];
        for site in good {
            assert_eq!(check_site(site), Ok(()), "{site}");
        }
        let longer = format!("{}com", "a.".repeat(126));
        let bad = [
            "localhost",
            "API.stripe.com",
            "api.stripe.com:443",
            "127.0.0.1",
            "127.1",
            "1.2.3.0x7f",
            "[::1]",
            "-a.com",
            "a-.com",
            "a..com",
            ".com",
            "a.com.",
            "https://a.com",
            "a.com/x",
            "*.a.com",
            &longer,
        ];
        for site in bad {
            assert!(check_site(site).is_err(), "{site}");
        }
    }

    /// A secret has a use, each known; sites go with requests and pages, 1
    /// to 10.
    #[test]
    fn uses_and_sites_go_together() {
        let (request, program) = (SecretUse::Request, SecretUse::Program);
        let page = SecretUse::Page;
        let one = sites(&["api.stripe.com"]);
        assert_eq!(check_uses(&[request], &one), Ok(()));
        assert_eq!(check_uses(&[program], &[]), Ok(()));
        assert_eq!(check_uses(&[page], &one), Ok(()));
        assert_eq!(check_uses(&[request, program], &one), Ok(()));
        assert_eq!(check_uses(&[program, page], &one), Ok(()));
        let eleven = (0..11).map(|n| format!("s{n}.com")).collect::<Vec<_>>();
        assert_eq!(check_uses(&[request], &eleven[..10]), Ok(()));

        let field = |uses: &[SecretUse], sites: &[String]| {
            check_uses(uses, sites).unwrap_err().field.unwrap()
        };
        assert_eq!(field(&[], &[]), SecretField::Uses);
        assert_eq!(field(&[SecretUse::Unknown], &[]), SecretField::Uses);
        assert_eq!(field(&[request], &[]), SecretField::Sites);
        assert_eq!(field(&[page], &[]), SecretField::Sites);
        assert_eq!(field(&[program, page], &[]), SecretField::Sites);
        assert_eq!(field(&[request], &eleven), SecretField::Sites);
        assert_eq!(field(&[page], &eleven), SecretField::Sites);
        assert_eq!(field(&[program], &one), SecretField::Sites);
        assert_eq!(
            field(&[request], &sites(&["10.0.0.1"])),
            SecretField::Sites
        );

        let refused = check("Key", "12345678", &[program], &[]).unwrap_err();
        assert_eq!(refused.field, Some(SecretField::Name));
        let refused = check("key", "1234", &[program], &[]).unwrap_err();
        assert_eq!(refused.field, Some(SecretField::Value));
        assert_eq!(check("key", "12345678", &[program], &[]), Ok(()));
    }
}
