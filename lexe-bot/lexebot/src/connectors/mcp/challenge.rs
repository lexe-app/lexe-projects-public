//! A server's `WWW-Authenticate` challenge (RFC 9110 section 11.6.1), in the
//! Bearer parameters a client signs in by (RFC 6750 section 3, RFC 9728
//! section 5.1).

use reqwest::header::{GetAll, HeaderValue};

use super::helpers::is_tchar;

/// The longest parameter kept; a longer one is no server's.
const MAX_PARAM_LEN: usize = 2048;

/// What a server's Bearer challenge said, each a stranger's text.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Challenge {
    /// `resource_metadata`: the URL of the server's protected resource
    /// metadata.
    pub resource_metadata: Option<String>,
    /// `scope`: the scopes the request needs, space-separated.
    pub scope: Option<String>,
    /// `error`, such as `invalid_token` or `insufficient_scope`.
    pub error: Option<String>,
}

impl Challenge {
    /// The Bearer challenge's parameters among a response's
    /// `WWW-Authenticate` values; the first of each is kept.
    pub(super) fn of(values: GetAll<'_, HeaderValue>) -> Self {
        let mut challenge = Self::default();
        let params = values
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(helpers::bearer_params);
        for (name, value) in params {
            let field = match name.as_str() {
                "resource_metadata" => &mut challenge.resource_metadata,
                "scope" => &mut challenge.scope,
                "error" => &mut challenge.error,
                _ => continue,
            };
            if field.is_none() && value.len() <= MAX_PARAM_LEN {
                *field = Some(value);
            }
        }
        challenge
    }

    /// Whether the token was refused for want of scope.
    pub(super) fn wants_scope(&self) -> bool {
        self.error.as_deref() == Some("insufficient_scope")
    }

    /// Why the server refused, in this client's words.
    pub(super) fn why(&self) -> &'static str {
        match self.wants_scope() {
            true => "The server needs more access than it was given",
            false => "The server needs the user to sign in",
        }
    }
}

mod helpers {
    use super::*;

    /// The parameters, named in lowercase, of the Bearer challenges in
    /// `header`, which may hold challenges of other schemes too.
    pub(super) fn bearer_params(header: &str) -> Vec<(String, String)> {
        let mut params = Vec::new();
        let mut bearer = false;
        let mut rest = header;
        loop {
            rest = rest.trim_start_matches([' ', '\t', ',']);
            let Some(first) = rest.chars().next() else {
                return params;
            };
            let len = rest.find(|c| !is_tchar(c)).unwrap_or(rest.len());
            if len == 0 {
                // Not a token: skip it, as a scheme's token68 may end in `=`.
                rest = &rest[first.len_utf8()..];
                continue;
            }
            let (token, after) = rest.split_at(len);
            let Some(value) =
                after.trim_start_matches([' ', '\t']).strip_prefix('=')
            else {
                // A challenge's scheme, which its parameters follow.
                bearer = token.eq_ignore_ascii_case("bearer");
                rest = after;
                continue;
            };
            let value = value.trim_start_matches([' ', '\t']);
            let (value, after) = match value.strip_prefix('"') {
                Some(quoted) => unquoted(quoted),
                None => {
                    let len =
                        value.find(|c| !is_tchar(c)).unwrap_or(value.len());
                    (value[..len].to_owned(), &value[len..])
                }
            };
            if bearer {
                params.push((token.to_ascii_lowercase(), value));
            }
            rest = after;
        }
    }

    /// The text of a quoted string whose opening quote is read, and what
    /// follows its closing quote. An unclosed one takes the rest.
    fn unquoted(quoted: &str) -> (String, &str) {
        let mut text = String::new();
        let mut chars = quoted.char_indices();
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => return (text, &quoted[at + 1..]),
                '\\' => text.extend(chars.next().map(|(_, c)| c)),
                c => text.push(c),
            }
        }
        (text, "")
    }
}

#[cfg(test)]
mod test {
    use reqwest::header::{HeaderMap, WWW_AUTHENTICATE};

    use super::*;

    fn challenge(values: &[&str]) -> Challenge {
        let mut headers = HeaderMap::new();
        for value in values {
            let value = HeaderValue::from_str(value).unwrap();
            headers.append(WWW_AUTHENTICATE, value);
        }
        Challenge::of(headers.get_all(WWW_AUTHENTICATE))
    }

    #[test]
    fn a_bearer_challenge_is_read_among_others() {
        let metadata = "https://mcp.example.com/.well-known/\
                        oauth-protected-resource/mcp";
        let header = format!(
            "Basic realm=\"a, b\", Negotiate abc+/==, Bearer \
             realm=\"mcp\", ERROR=insufficient_scope, \
             scope = \"files:read \\\"files:write\\\"\", \
             resource_metadata=\"{metadata}\""
        );
        let expected = Challenge {
            resource_metadata: Some(metadata.to_owned()),
            scope: Some("files:read \"files:write\"".to_owned()),
            error: Some("insufficient_scope".to_owned()),
        };
        assert_eq!(challenge(&[&header]), expected);

        // In a header of its own, after another scheme's, or unclosed.
        let headers = ["Basic realm=\"x\"", "Bearer error=\"invalid_token\""];
        let invalid = Challenge {
            error: Some("invalid_token".to_owned()),
            ..Challenge::default()
        };
        assert_eq!(challenge(&headers), invalid);
        assert_eq!(challenge(&["Bearer error=\"invalid_token"]), invalid);

        // Other schemes' parameters, and none, say nothing.
        assert_eq!(challenge(&["Basic scope=\"a\""]), Challenge::default());
        assert_eq!(challenge(&[]), Challenge::default());
        let long = format!("Bearer scope=\"{}\"", "a".repeat(2049));
        assert_eq!(challenge(&[&long]), Challenge::default());
    }
}
