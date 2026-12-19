//! `secret_request`: an HTTPS request that `lexebot` makes itself, with one
//! of the user's secrets in place of `{{secret}}`, to one of the sites the
//! user named for it, so that the agent gets the answer and never the
//! value.
//!
//! Only the public internet is reached: the client's resolver gives it only
//! the public addresses of a site's name ([`PublicOnly`]), so that each
//! connection is checked where it is made, and no proxy from the
//! environment stands in between. No error and no log line holds the URL
//! with the value in it, a header's value or the body.

use std::{
    collections::VecDeque,
    error::Error,
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use lexe_bot_agent::tools::{
    Tool, ToolContext, ToolError, shell::ShellTool, truncate,
};
use lexe_bot_core::log::{Gate, Mode, SecretUse};
use reqwest::{
    Method, Url,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{self, HeaderMap, HeaderName, HeaderValue},
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use super::{Kept, Reach, SecretSource};
use crate::untrusted;

/// Makes an HTTPS request with one of the user's secrets.
pub(super) struct SecretRequest {
    source: Arc<dyn SecretSource>,
    http: reqwest::Client,
    /// When the requests of the last [`Self::WINDOW`] were sent, the oldest
    /// first.
    sent: Mutex<VecDeque<Instant>>,
    /// A test's server, in place of every site.
    #[cfg(any(test, feature = "test-utils"))]
    local: Option<std::net::SocketAddr>,
}

#[derive(Deserialize)]
struct Input {
    secret: String,
    url: String,
    method: Option<String>,
    #[serde(default)]
    headers: Map<String, Value>,
    body: Option<String>,
}

/// A request ready to send, with the secret's value in it, which neither
/// its `Debug` nor anything else shows.
struct Ready {
    /// The site it goes to, as the model wrote it.
    site: String,
    method: Method,
    url: Url,
    headers: HeaderMap,
    body: Option<String>,
}

/// What the site answered.
struct Answer {
    status: u16,
    content_type: Option<String>,
    location: Option<String>,
    body: Vec<u8>,
    /// Whether the body went on past [`SecretRequest::MAX_READ`].
    cut: bool,
}

/// Resolves a site's name to its public addresses alone, as the client's
/// resolver, so that every connection the client makes is checked, not a
/// lookup before it, after which the name could resolve elsewhere.
pub(crate) struct PublicOnly;

/// Why a site's name resolved to no public address.
#[derive(Debug)]
pub(super) struct NotPublic;

impl SecretRequest {
    /// What stands for the secret's value.
    const PLACEHOLDER: &str = "{{secret}}";
    /// [`Self::PLACEHOLDER`] in a URL's path, as a URL encodes it.
    const PLACEHOLDER_IN_PATH: &str = "%7B%7Bsecret%7D%7D";
    const MAX_HEADERS: usize = 20;
    /// The headers the client sets itself.
    const OWN_HEADERS: [HeaderName; 4] = [
        header::HOST,
        header::CONTENT_LENGTH,
        header::TRANSFER_ENCODING,
        header::CONNECTION,
    ];
    /// The longest body sent, in bytes.
    const MAX_BODY: usize = 256 << 10;
    /// The most of an answer's body read, in bytes.
    const MAX_READ: usize = 1 << 20;
    const TIMEOUT: Duration = Duration::from_secs(30);
    /// The most requests sent in any [`Self::WINDOW`]. A home builds one
    /// [`SecretRequest`], so its chats and routines share this bound.
    const MAX_SENT: usize = 60;
    const WINDOW: Duration = Duration::from_secs(60);
    const DESCRIPTION: &str = "Make an HTTPS request with one of the \
        user's secrets, by its name: lexe.bot puts its value in place of \
        {{secret}} in the URL's path or query, a header's value or the \
        body, makes the request, and gives you the status, the content \
        type and the body. The URL's host must be one of the secret's \
        sites. Redirects are not followed.";

    pub(super) fn new(source: Arc<dyn SecretSource>, reach: Reach) -> Self {
        let builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(Self::TIMEOUT)
            .user_agent("lexe.bot");
        let builder = match &reach {
            Reach::Public =>
                builder.https_only(true).dns_resolver(Arc::new(PublicOnly)),
            #[cfg(any(test, feature = "test-utils"))]
            Reach::Local(_) => builder,
        };
        Self {
            source,
            http: builder.build().expect("A client builds"),
            sent: Mutex::default(),
            #[cfg(any(test, feature = "test-utils"))]
            local: match reach {
                Reach::Public => None,
                Reach::Local(addr) => Some(addr),
            },
        }
    }

    /// The request that `input` asks for, with `kept`'s value in it, if
    /// `kept` may go where it asks.
    fn ready(input: Input, kept: &Kept) -> Result<Ready, String> {
        let Input {
            secret: name,
            url,
            method,
            headers,
            body,
        } = input;
        let method = match method.as_deref().unwrap_or("GET") {
            "GET" => Method::GET,
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "PATCH" => Method::PATCH,
            "DELETE" => Method::DELETE,
            _ => return Err("method is GET, POST, PUT, PATCH or DELETE".into()),
        };
        if headers.len() > Self::MAX_HEADERS {
            let max = Self::MAX_HEADERS;
            return Err(format!("A request has at most {max} headers"));
        }
        if body
            .as_ref()
            .is_some_and(|body| body.len() > Self::MAX_BODY)
        {
            return Err("A body is at most 256 KiB".to_owned());
        }

        let secret = &kept.secret;
        let sites = secret.sites.join(", ");
        super::check_use(secret, SecretUse::Request)?;
        let elsewhere = || {
            format!(
                "{name} may go only to an https URL whose host is one of its \
                 sites, without a port: {sites}"
            )
        };
        // A site is a domain name, never an IP address.
        let mut url = Url::parse(&url).map_err(|_| elsewhere())?;
        if !super::on_sites(&url, &secret.sites) {
            return Err(elsewhere());
        }
        let site = url.host_str().unwrap_or_default().to_owned();
        if !url.username().is_empty() || url.password().is_some() {
            return Err("Put the secret in a header, not in the URL's user \
                        name or password"
                .to_owned());
        }

        // The value goes where the placeholder is, encoded in the URL, so
        // that it adds no part to it.
        let value = kept.value.expose();
        let encoded = helpers::encoded(value);
        let mut placed = 0;
        let mut put = |text: &str, placeholders: &[&str], value: &str| {
            let mut text = text.to_owned();
            for placeholder in placeholders {
                placed += text.matches(placeholder).count();
                text = text.replace(placeholder, value);
            }
            text
        };
        let both = [Self::PLACEHOLDER, Self::PLACEHOLDER_IN_PATH];
        let path = put(url.path(), &both, &encoded);
        url.set_path(&path);
        if let Some(query) =
            url.query().map(|query| put(query, &both, &encoded))
        {
            url.set_query(Some(&query));
        }
        let mut map = HeaderMap::new();
        for (key, text) in headers {
            let header = HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| format!("{key} isn't a header's name"))?;
            if Self::OWN_HEADERS.contains(&header) {
                return Err(format!("lexe.bot sets {header} itself"));
            }
            let Value::String(text) = text else {
                return Err(format!("{key}'s value isn't text"));
            };
            let text = put(&text, &[Self::PLACEHOLDER], value);
            let text = HeaderValue::from_str(&text)
                .map_err(|_| format!("{key}'s value isn't a header's"))?;
            map.append(header, text);
        }
        let body = body.map(|body| put(&body, &[Self::PLACEHOLDER], value));
        if placed == 0 {
            return Err(format!(
                "Put {} where {name}'s value goes: in the URL's path or \
                 query, a header's value or the body",
                Self::PLACEHOLDER
            ));
        }
        Ok(Ready {
            site,
            method,
            url,
            headers: map,
            body,
        })
    }

    /// Counts a request about to be sent, or refuses it, saying when to try
    /// again, if [`Self::MAX_SENT`] were sent in the last [`Self::WINDOW`].
    fn count(&self) -> Result<(), String> {
        let now = Instant::now();
        let mut sent = self.sent.lock().unwrap();
        sent.retain(|&at| now - at < Self::WINDOW);
        if sent.len() < Self::MAX_SENT {
            sent.push_back(now);
            return Ok(());
        }

        // The wait until the oldest leaves the window, in seconds rounded up.
        let wait = sent[0] + Self::WINDOW - now;
        let secs = wait.as_secs() + u64::from(wait.subsec_nanos() > 0);
        Err(format!(
            "Too many requests with secrets in the last minute. Try again \
             in {secs} seconds."
        ))
    }

    /// Sends `ready`, and reads the answer, its body to [`Self::MAX_READ`].
    async fn send(&self, ready: Ready) -> Result<Answer, String> {
        let Ready {
            site,
            method,
            url,
            headers,
            body,
        } = ready;
        #[cfg(any(test, feature = "test-utils"))]
        let (url, headers) = match self.local {
            None => (url, headers),
            Some(addr) => helpers::local(addr, &site, url, headers),
        };
        let mut request = self.http.request(method, url).headers(headers);
        if let Some(body) = body {
            request = request.body(body);
        }

        let failed = |e: reqwest::Error| {
            let e = e.without_url();
            if helpers::source::<NotPublic>(&e).is_some() {
                return format!("{site} isn't on the public internet");
            }
            let secs = Self::TIMEOUT.as_secs();
            match e.is_timeout() {
                true => format!("{site} didn't answer in {secs} seconds"),
                false if e.is_connect() =>
                    format!("Couldn't connect to {site}"),
                false => format!("The request to {site} failed"),
            }
        };
        let mut response = request.send().await.map_err(failed)?;
        let text = |name| {
            let value = response.headers().get(name)?;
            Some(String::from_utf8_lossy(value.as_bytes()).into_owned())
        };
        let content_type = text(header::CONTENT_TYPE);
        let location = text(header::LOCATION);
        let status = response.status();

        let mut body = Vec::new();
        let mut cut = false;
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            let room = Self::MAX_READ - body.len();
            body.extend_from_slice(&chunk[..chunk.len().min(room)]);
            if chunk.len() > room {
                cut = true;
                break;
            }
        }
        Ok(Answer {
            status: status.as_u16(),
            content_type,
            location: location.filter(|_| status.is_redirection()),
            body,
            cut,
        })
    }
}

#[async_trait]
impl Tool for SecretRequest {
    fn name(&self) -> &str {
        "secret_request"
    }

    fn description(&self) -> &str {
        Self::DESCRIPTION
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "secret": {
                    "type": "string",
                    "description": "The secret's name",
                },
                "url": {
                    "type": "string",
                    "description": "An https URL whose host is one of the \
                        secret's sites",
                },
                "method": {
                    "type": "string",
                    "enum": ["GET", "POST", "PUT", "PATCH", "DELETE"],
                    "description": "GET by default",
                },
                "headers": {
                    "type": "object",
                    "additionalProperties": { "type": "string" },
                    "description": "At most 20, by name",
                },
                "body": {
                    "type": "string",
                    "description": "Text, at most 256 KiB",
                },
            },
            "required": ["secret", "url"],
        })
    }

    /// As `shell`'s, as the request may change anything the secret lets it.
    fn gate(&self, mode: Mode, input: &Value) -> Option<Gate> {
        ShellTool.gate(mode, input)
    }

    fn snippet(&self) -> Option<&str> {
        Some("Call a site with one of the user's secrets")
    }

    fn guidelines(&self) -> &[&str] {
        &[untrusted::GUIDELINE]
    }

    async fn run(
        &self,
        input: Value,
        _: &mut ToolContext<'_>,
    ) -> Result<String, ToolError> {
        let input = serde_json::from_value::<Input>(input).map_err(|e| {
            ToolError::Failed(format!("Invalid arguments: {e}"))
        })?;
        let kept = self.source.secret(&input.secret).await;
        let kept = kept.map_err(ToolError::Failed)?;
        let ready = Self::ready(input, &kept).map_err(ToolError::Failed)?;
        self.count().map_err(ToolError::Failed)?;
        let answer = self.send(ready).await.map_err(ToolError::Failed)?;
        Ok(answer.shown().to_string())
    }
}

impl Answer {
    /// The most of a redirect's `Location` shown, in characters.
    const MAX_LOCATION: usize = 2048;

    /// What the model reads: the status, and the site's own words framed as
    /// a stranger's. A body that isn't text gives its size alone.
    fn shown(&self) -> Value {
        let mut shown = json!({ "status": self.status });
        if let Some(content_type) = &self.content_type {
            shown["content_type"] = untrusted::short(content_type);
        }
        if let Some(location) = &self.location {
            shown["location"] = untrusted::chars(location, Self::MAX_LOCATION);
            shown["redirect"] = "Not followed".into();
        }
        let Some(text) = self.text() else {
            let read = self.body.len();
            let size = match self.cut {
                true => format!("over {read} bytes"),
                false => format!("{read} bytes"),
            };
            shown["body_size"] = size.into();
            return shown;
        };
        shown["body"] = helpers::framed(text, self.cut);
        shown
    }

    /// The body as text, if it is: valid UTF-8, of a textual type or none.
    /// A body cut short may end inside a character, which is left out.
    fn text(&self) -> Option<&str> {
        let textual = self.content_type.as_deref().is_none_or(|kind| {
            let kind = kind.split(';').next().unwrap_or_default();
            let kind = kind.trim().to_ascii_lowercase();
            let other = [
                "application/json",
                "application/xml",
                "application/javascript",
                "application/x-www-form-urlencoded",
            ];
            kind.starts_with("text/")
                || kind.ends_with("+json")
                || kind.ends_with("+xml")
                || other.contains(&kind.as_str())
        });
        if !textual {
            return None;
        }
        match std::str::from_utf8(&self.body) {
            Ok(text) => Some(text),
            Err(e) if self.cut && e.error_len().is_none() =>
                std::str::from_utf8(&self.body[..e.valid_up_to()]).ok(),
            Err(_) => None,
        }
    }
}

impl PublicOnly {
    /// Whether `error`, a request's, is this resolver's refusal of a name
    /// that has no public address.
    pub(crate) fn refused(error: &reqwest::Error) -> bool {
        helpers::source::<NotPublic>(error).is_some()
    }

    /// The public addresses among `found`, if there are any.
    pub(super) fn public(
        found: impl Iterator<Item = SocketAddr>,
    ) -> Result<Vec<SocketAddr>, NotPublic> {
        let public = found
            .filter(|addr| Self::admits(addr.ip()))
            .collect::<Vec<_>>();
        match public.is_empty() {
            true => Err(NotPublic),
            false => Ok(public),
        }
    }

    /// Whether `ip` is on the public internet. An IPv4 address is unless it
    /// is unspecified, loopback, private, link-local (the cloud's metadata
    /// address is), carrier-grade NAT, multicast, reserved, set aside for
    /// protocols, documentation or benchmarks, or Azure's platform address.
    /// An IPv6 address is only by [`Self::admits_v6`], or by the IPv4
    /// address mapped into it.
    pub(crate) fn admits(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(ip) => Self::admits_v4(ip),
            IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
                Some(ip) => Self::admits_v4(ip),
                None => Self::admits_v6(ip),
            },
        }
    }

    fn admits_v4(ip: Ipv4Addr) -> bool {
        let [a, b, c, _] = ip.octets();
        let this_network = a == 0;
        let carrier_nat = a == 100 && (64..128).contains(&b);
        let protocols = [a, b, c] == [192, 0, 0];
        let benchmarks = a == 198 && (18..20).contains(&b);
        // 240.0.0.0/4, the broadcast address among them.
        let reserved = a >= 240;
        // Azure's wire server, which serves the VM that reaches it.
        let platform = ip == Ipv4Addr::new(168, 63, 129, 16);
        !(this_network
            || ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || carrier_nat
            || protocols
            || ip.is_documentation()
            || benchmarks
            || ip.is_multicast()
            || reserved
            || platform)
    }

    /// Admits global unicast, `2000::/3`, less the ranges set aside within
    /// it, and NAT64's well-known prefix by its IPv4, and nothing else.
    fn admits_v6(ip: Ipv6Addr) -> bool {
        let segments = ip.segments();
        let [s0, s1, .., s6, s7] = segments;
        if segments[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
            let [high, low] = [s6, s7].map(u32::from);
            return Self::admits_v4(Ipv4Addr::from((high << 16) | low));
        }
        let global_unicast = s0 & 0xe000 == 0x2000;
        // `2001::/23`: Teredo, and the IETF's other protocol assignments.
        let protocols = s0 == 0x2001 && s1 < 0x200;
        // `2001:db8::/32` and `3fff::/20`.
        let documentation =
            (s0 == 0x2001 && s1 == 0xdb8) || (s0 == 0x3fff && s1 < 0x1000);
        let six_to_four = s0 == 0x2002;
        global_unicast && !(protocols || documentation || six_to_four)
    }
}

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let found = tokio::net::lookup_host((host.as_str(), 0)).await?;
            let public = Self::public(found)?;
            let addrs = Box::new(public.into_iter()) as Addrs;
            Ok::<_, Box<dyn Error + Send + Sync>>(addrs)
        })
    }
}

impl fmt::Display for NotPublic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The site isn't on the public internet")
    }
}

impl Error for NotPublic {}

mod helpers {
    use super::*;

    /// `text`, framed, and cut as `read` cuts a file: to whole lines within
    /// [`truncate::MAX_LINES`] and [`truncate::MAX_BYTES`], or to the start
    /// of a first line longer than that. `read_cut` says that the text is
    /// only the start of the body.
    pub(super) fn framed(text: &str, read_cut: bool) -> Value {
        let kept =
            truncate::head(text, truncate::MAX_LINES, truncate::MAX_BYTES);
        let mut cut = Vec::new();
        let body = match kept.cut_by {
            None => kept.content,
            Some(_) if kept.first_line_exceeds_limit => {
                let (end, len) = (truncate::MAX_BYTES, text.len());
                let end = text.floor_char_boundary(end);
                cut.push(format!(
                    "Only its first {end} of {len} bytes are shown"
                ));
                text[..end].to_owned()
            }
            Some(_) => {
                let (lines, total) = (kept.output_lines, kept.total_lines);
                cut.push(format!(
                    "Only its first {lines} of {total} lines are shown"
                ));
                kept.content
            }
        };
        if read_cut {
            cut.push("Only its first 1 MiB was read".to_owned());
        }
        let mut framed = json!({ "untrusted": body });
        if !cut.is_empty() {
            framed["cut"] = cut.join(". ").into();
        }
        framed
    }

    /// The request to `url` with `headers`, sent to the test's server at
    /// `addr` in place of `site`, over plain HTTP.
    #[cfg(any(test, feature = "test-utils"))]
    pub(super) fn local(
        addr: std::net::SocketAddr,
        site: &str,
        url: Url,
        mut headers: HeaderMap,
    ) -> (Url, HeaderMap) {
        let host = HeaderValue::from_str(site).expect("A site is a header");
        headers.insert(header::HOST, host);
        let mut local = Url::parse(&format!("http://{addr}")).expect("A URL");
        local.set_path(url.path());
        local.set_query(url.query());
        (local, headers)
    }

    /// `value`, percent-encoded but for the characters a URL never
    /// reserves, so that it adds no part to the URL it goes into.
    pub(super) fn encoded(value: &str) -> String {
        let unreserved =
            |b: u8| b.is_ascii_alphanumeric() || b"-._~".contains(&b);
        value
            .bytes()
            .map(|b| match unreserved(b) {
                true => char::from(b).to_string(),
                false => format!("%{b:02X}"),
            })
            .collect()
    }

    /// The first error of type `E` in `error`'s sources.
    pub(super) fn source<'a, E: Error + 'static>(
        error: &'a (dyn Error + 'static),
    ) -> Option<&'a E> {
        let mut source = error.source();
        while let Some(error) = source {
            if let Some(found) = error.downcast_ref::<E>() {
                return Some(found);
            }
            source = error.source();
        }
        None
    }
}
