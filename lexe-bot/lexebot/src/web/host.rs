//! The fetch of a home without a computer, which this process makes on the
//! host in place of curl on the computer. A fetch may reach only the public
//! internet, never the host or the networks beside it. So:
//! - a name resolves only to its public addresses ([`PublicOnly`]), so the
//!   address of each connection is checked;
//! - an address in place of a name must be public too;
//! - each redirect is followed here and checked as the first address was.

use std::{error::Error, net::IpAddr, sync::Arc, time::Duration};

use reqwest::{
    Response, StatusCode, Url,
    dns::Resolve,
    header::{self, HeaderValue},
    redirect::Policy,
};

use super::{Facts, Fetch, Fetched, ReadPage, Unanswered};
use crate::user_secrets::{Reach, request::PublicOnly};

#[cfg(test)]
mod test;

/// Fetches pages and pictures from this process, for a home without a
/// computer.
#[derive(Clone)]
pub(crate) struct HostFetcher {
    http: reqwest::Client,
}

impl HostFetcher {
    /// The statuses whose `Location` it follows, as curl's `--location`
    /// does.
    const REDIRECTS: [StatusCode; 5] = [
        StatusCode::MOVED_PERMANENTLY,
        StatusCode::FOUND,
        StatusCode::SEE_OTHER,
        StatusCode::TEMPORARY_REDIRECT,
        StatusCode::PERMANENT_REDIRECT,
    ];

    /// A fetcher that reaches the sites as `reach` says.
    pub(crate) fn new(reach: Reach) -> Self {
        Self::reaching(reach, usize::MAX)
    }

    /// A fetcher for an incognito turn. It keeps no connection to a site
    /// once it has the answer, as the client tends those in tasks of its
    /// own, which log the site's name outside the turn's private scope.
    pub(crate) fn incognito(reach: Reach) -> Self {
        Self::reaching(reach, 0)
    }

    fn reaching(reach: Reach, max_idle: usize) -> Self {
        match reach {
            Reach::Public => Self::resolving(PublicOnly, max_idle),
            #[cfg(any(test, feature = "test-utils"))]
            Reach::Local(addr) => Self::resolving(Everywhere(addr), max_idle),
        }
    }

    /// A fetcher whose client resolves names with `resolver`, follows no
    /// redirect itself, uses no proxy from the environment, and keeps at
    /// most `max_idle` idle connections to a site.
    fn resolving(resolver: impl Resolve + 'static, max_idle: usize) -> Self {
        let http = reqwest::Client::builder()
            .pool_max_idle_per_host(max_idle)
            .redirect(Policy::none())
            .no_proxy()
            .user_agent(ReadPage::USER_AGENT)
            .dns_resolver(Arc::new(resolver))
            .build()
            .expect("A client builds");
        Self { http }
    }

    /// Fetches `url` with `fetch`'s header and bounds, following redirects.
    pub(super) async fn get(&self, url: &Url, fetch: &Fetch) -> Fetched {
        let bound = Duration::from_secs(fetch.max_secs);
        let followed = tokio::time::timeout(bound, self.follow(url, fetch));
        let fetched = followed.await.unwrap_or(Err(Unanswered::TimedOut));
        fetched.unwrap_or_else(Fetched::failed)
    }

    /// Fetches `url`, then each address a redirect leads to, at most
    /// [`ReadPage::MAX_REDIRECTS`] of them: the last answer.
    async fn follow(
        &self,
        url: &Url,
        fetch: &Fetch,
    ) -> Result<Fetched, Unanswered> {
        let mut url = url.clone();
        let mut redirects = 0;
        loop {
            helpers::check(&url)?;
            let response = self
                .http
                .get(url.clone())
                .header(header::ACCEPT, fetch.accept)
                .send()
                .await
                .map_err(|e| helpers::failed(&url, e))?;
            let moved = Self::REDIRECTS.contains(&response.status());
            let location = response.headers().get(header::LOCATION);
            let next = location
                .filter(|_| moved)
                .map(|location| helpers::next(&url, location));
            let Some(next) = next else {
                let max = fetch.max_bytes;
                return helpers::answer(response, url, redirects, max).await;
            };
            if redirects == ReadPage::MAX_REDIRECTS {
                let max = ReadPage::MAX_REDIRECTS;
                let why = format!("it redirected more than {max} times");
                return Err(Unanswered::Failed(why));
            }
            url = next?;
            redirects += 1;
        }
    }
}

/// Resolves every name to a test's server.
#[cfg(any(test, feature = "test-utils"))]
struct Everywhere(std::net::SocketAddr);

#[cfg(any(test, feature = "test-utils"))]
impl Resolve for Everywhere {
    fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let addrs = Box::new(std::iter::once(self.0)) as reqwest::dns::Addrs;
        let resolved = Ok::<_, Box<dyn Error + Send + Sync>>(addrs);
        Box::pin(std::future::ready(resolved))
    }
}

mod helpers {
    use super::*;

    /// The client connects to an address in place of a host name without
    /// its resolver, so [`PublicOnly`] never sees the address. Thus this
    /// refuses `url` if its host is an address off the public internet.
    pub(super) fn check(url: &Url) -> Result<(), Unanswered> {
        // An IPv6 address is in brackets.
        let host = url.host_str().unwrap_or_default();
        let ip = host.trim_start_matches('[').trim_end_matches(']');
        match ip.parse::<IpAddr>() {
            Ok(ip) if !PublicOnly::admits(ip) => Err(not_public(host)),
            _ => Ok(()),
        }
    }

    /// Where a redirect from `url` to `location` leads, which must be an
    /// http or https address.
    pub(super) fn next(
        url: &Url,
        location: &HeaderValue,
    ) -> Result<Url, Unanswered> {
        let next = location.to_str().ok();
        let next = next.and_then(|location| url.join(location).ok());
        let next = next.ok_or_else(|| {
            Unanswered::Failed("a redirect led to no address".to_owned())
        })?;
        match next.scheme() {
            "http" | "https" => Ok(next),
            scheme => Err(Unanswered::Failed(format!(
                "a redirect led to a {scheme} address, which isn't http or \
                 https"
            ))),
        }
    }

    /// Reads the last answer, `response` from `url`, up to `max` bytes of
    /// its body. As with curl's `--max-filesize`, a body whose stated
    /// length is over `max` isn't read at all.
    pub(super) async fn answer(
        mut response: Response,
        url: Url,
        redirects: u32,
        max: usize,
    ) -> Result<Fetched, Unanswered> {
        let code = response.status().as_u16();
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .trim()
            .to_owned();
        let mut body = Vec::new();
        let mut cut = response
            .content_length()
            .is_some_and(|length| length > max as u64);
        while !cut {
            let chunk = response.chunk().await;
            let Some(chunk) = chunk.map_err(|e| failed(&url, e))? else {
                break;
            };
            cut = body.len() + chunk.len() > max;
            if !cut {
                body.extend_from_slice(&chunk);
            }
        }
        let facts = Facts {
            code,
            redirects,
            content_type,
            url: url.into(),
        };
        Ok(Fetched {
            body,
            cut,
            got: Ok(facts),
        })
    }

    /// Why the request to `url` failed, from its `error`.
    pub(super) fn failed(url: &Url, error: reqwest::Error) -> Unanswered {
        let host = url.host_str().unwrap_or_default();
        if PublicOnly::refused(&error) {
            return not_public(host);
        }
        // The innermost cause is the most specific, such as a DNS or TLS
        // error.
        let error = error.without_url();
        let mut cause: &dyn Error = &error;
        while let Some(source) = cause.source() {
            cause = source;
        }
        Unanswered::Failed(format!("the request to {host} failed: {cause}"))
    }

    fn not_public(host: &str) -> Unanswered {
        Unanswered::Failed(format!("{host} isn't on the public internet"))
    }
}
