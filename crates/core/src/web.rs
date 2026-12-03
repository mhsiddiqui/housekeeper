//! Housekeeper's own lookups on the web (decision D61): package registries (PyPI, crates.io), a project's latest
//! release, for the updates no package manager on the machine can tell about.
//!
//! Every lookup goes through one [`WebClient`], which `Host` holds as it holds the `CommandRunner`, so tests answer
//! from recorded responses. The real one, [`HttpsClient`], speaks HTTPS only, trusts the system's certificate store,
//! names Housekeeper in its `User-Agent`, sends no cookies or credentials (D15) and gives up after [`WEB_TIMEOUT`].
//! [`Host::fetch`] adds what every lookup needs: answers kept in Housekeeper's cache with their `ETag` and asked again
//! with `If-None-Match`, and a site's rate limit respected by not asking until it resets (GitHub allows 60 lookups an
//! hour without an account; a revalidated answer does not count).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::{Certificate, RootCerts, TlsConfig, TlsProvider};

use crate::history::unix_now;
use crate::host::Host;
use crate::source::SourceError;
use crate::text::utc_timestamp;

/// What Housekeeper calls itself on the web.
pub const USER_AGENT: &str = concat!(
    "housekeeper/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/mhsiddiqui/housekeeper)"
);

/// How long one lookup may take, connecting and reading included.
pub const WEB_TIMEOUT: Duration = Duration::from_secs(30);

/// How long one download may take: an app's new build can be hundreds of megabytes on a slow line.
pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(2 * 60 * 60);

/// The largest answer read: PyPI's description of a project with many releases runs to megabytes.
const BODY_LIMIT: u64 = 64 * 1024 * 1024;

/// The largest file downloaded.
const DOWNLOAD_LIMIT: u64 = 8 * 1024 * 1024 * 1024;

/// An answer, whatever its status.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebResponse {
    pub status: u16,
    /// Header names in lower case.
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl WebResponse {
    /// A `200 OK` with `body`.
    pub fn ok(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: body.into(),
        }
    }

    /// The first value of the header `name` (lower case).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Makes GET requests. Implementations must not follow anything but HTTPS.
pub trait WebClient: Send + Sync {
    /// GET `url` with `headers` (names in lower case): the answer with any status, or why there was none.
    fn get(&self, url: &str, headers: &[(&str, String)]) -> Result<WebResponse, String>;

    /// GET `url` and write its body to `to` when the answer is `200 OK`: the answer's status, or why there was none.
    /// For files (a new build of an app), so it may take up to [`DOWNLOAD_TIMEOUT`].
    fn download(&self, url: &str, to: &mut dyn Write) -> Result<u16, String>;
}

/// No web access: every lookup fails. What a `Host` has until it is given a client.
pub struct Offline;

impl WebClient for Offline {
    fn get(&self, _: &str, _: &[(&str, String)]) -> Result<WebResponse, String> {
        Err("Housekeeper has no web access here".to_string())
    }

    fn download(&self, _: &str, _: &mut dyn Write) -> Result<u16, String> {
        Err("Housekeeper has no web access here".to_string())
    }
}

/// The real client: `ureq` over rustls, trusting the certificates the system trusts. Built on first use, so a run
/// that looks nothing up never reads the certificate store.
#[derive(Default)]
pub struct HttpsClient {
    agent: OnceLock<Result<Agent, String>>,
}

impl HttpsClient {
    pub fn new() -> Self {
        Self::default()
    }
}

/// The agent: HTTPS only, the system's certificate store, Housekeeper's `User-Agent`, [`WEB_TIMEOUT`], every status
/// an answer rather than an error. A proxy set in the environment (`HTTPS_PROXY`, `ALL_PROXY`) is used, as ureq reads
/// it by default.
fn agent() -> Result<Agent, String> {
    let found = rustls_native_certs::load_native_certs();
    let roots: Vec<Certificate<'static>> = found
        .certs
        .iter()
        .map(|der| Certificate::from_der(der.as_ref()).to_owned())
        .collect();
    if roots.is_empty() {
        let why = found.errors.first().map(|e| format!(": {e}")).unwrap_or_default();
        return Err(format!("no trusted certificates were found on this system{why}"));
    }
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .root_certs(RootCerts::Specific(Arc::new(roots)))
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    Ok(Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .user_agent(USER_AGENT)
        .timeout_global(Some(WEB_TIMEOUT))
        .http_status_as_error(false)
        .build()
        .into())
}

impl WebClient for HttpsClient {
    fn get(&self, url: &str, headers: &[(&str, String)]) -> Result<WebResponse, String> {
        let agent = self.agent.get_or_init(agent).as_ref().map_err(String::clone)?;
        let mut request = agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, value.as_str());
        }
        let mut response = request.call().map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(name, value)| Some((name.as_str().to_string(), value.to_str().ok()?.to_string())))
            .collect();
        // Text answers are UTF-8; the start of a binary one (a `.zsync` file's header) is read as text, lossily.
        let body = response
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(|e| e.to_string())?;
        let body = String::from_utf8_lossy(&body).into_owned();
        Ok(WebResponse { status, headers, body })
    }

    fn download(&self, url: &str, to: &mut dyn Write) -> Result<u16, String> {
        let agent = self.agent.get_or_init(agent).as_ref().map_err(String::clone)?;
        let mut response = agent
            .get(url)
            .config()
            .timeout_global(Some(DOWNLOAD_TIMEOUT))
            .build()
            .call()
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        if status != 200 {
            return Ok(status);
        }
        let mut body = response.body_mut().with_config().limit(DOWNLOAD_LIMIT).reader();
        io::copy(&mut body, to).map_err(|e| e.to_string())?;
        Ok(status)
    }
}

/// What a lookup found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fetched {
    /// The answer's text (from the cache when the site said it had not changed).
    Found(String),
    /// The site has no such thing (`404`, `410`).
    Missing,
}

/// A cached answer, kept under `$XDG_CACHE_HOME/housekeeper/web/` by its address's hash.
#[derive(Serialize, Deserialize)]
struct Cached {
    url: String,
    etag: String,
    body: String,
}

impl Host {
    /// GET `url` (HTTPS only) through the host's [`WebClient`]. An answer with an `ETag` is kept in Housekeeper's cache
    /// and asked again with `If-None-Match`, so an unchanged one costs the site nothing. A site that says its rate
    /// limit is used up (`429`, or `403` with `x-ratelimit-remaining: 0`, as GitHub answers) is not asked again until
    /// the time it gives.
    pub fn fetch(&self, url: &str) -> Result<Fetched, SourceError> {
        self.fetch_with(url, None)
    }

    /// The first `bytes` bytes of `url`, asked for with a `Range` header (a whole answer is cut), and kept like
    /// [`Host::fetch`] keeps answers: for the header of a large file, such as a `.zsync` file's.
    pub fn fetch_start(&self, url: &str, bytes: u64) -> Result<Fetched, SourceError> {
        self.fetch_with(url, Some(bytes))
    }

    fn fetch_with(&self, url: &str, start: Option<u64>) -> Result<Fetched, SourceError> {
        let failed = |reason: String| SourceError::Web {
            url: url.to_string(),
            reason,
        };
        let Some(site) = url.strip_prefix("https://").and_then(|rest| rest.split('/').next()) else {
            return Err(failed("only https:// addresses are looked up".to_string()));
        };
        let limit_file = web_dir(self).join("limits").join(site);
        if let Some(until) = self
            .read_optional(&limit_file)?
            .and_then(|text| text.trim().parse::<i64>().ok())
        {
            if until > unix_now() {
                return Err(failed(limit_reached(site, until)));
            }
        }
        let key = match start {
            Some(bytes) => format!("{url}#bytes=0-{}", bytes.saturating_sub(1)),
            None => url.to_string(),
        };
        let cache_file = web_dir(self).join(format!("{}.json", hash(&key)));
        let cached = self
            .read_optional(&cache_file)?
            .and_then(|text| serde_json::from_str::<Cached>(&text).ok())
            .filter(|cached| cached.url == key);
        let mut headers: Vec<(&str, String)> = cached
            .iter()
            .map(|cached| ("if-none-match", cached.etag.clone()))
            .collect();
        if let Some(bytes) = start {
            headers.push(("range", format!("bytes=0-{}", bytes.saturating_sub(1))));
        }
        let response = self.web().get(url, &headers).map_err(failed)?;
        if let Some(until) = limit_until(&response) {
            self.write_atomic(&limit_file, until.to_string().as_bytes())?;
            if matches!(response.status, 403 | 429) {
                return Err(failed(limit_reached(site, until)));
            }
        }
        match (response.status, cached) {
            (304, Some(cached)) => Ok(Fetched::Found(cached.body)),
            (200 | 206, _) => {
                let mut body = response.body.clone();
                if let Some(bytes) = start.and_then(|bytes| usize::try_from(bytes).ok()) {
                    let mut end = bytes.min(body.len());
                    while !body.is_char_boundary(end) {
                        end -= 1;
                    }
                    body.truncate(end);
                }
                if let Some(etag) = response.header("etag") {
                    let entry = Cached {
                        url: key,
                        etag: etag.to_string(),
                        body: body.clone(),
                    };
                    let json = serde_json::to_vec(&entry).map_err(|e| failed(e.to_string()))?;
                    self.write_atomic(&cache_file, &json)?;
                }
                Ok(Fetched::Found(body))
            }
            (404 | 410, _) => Ok(Fetched::Missing),
            (status, _) => Err(failed(format!("the site answered HTTP {status}"))),
        }
    }

    /// Downloads `url` (HTTPS only) into a new file at `to`, making its folder; nothing may be there yet. A download
    /// that fails, or answers anything but `200 OK`, leaves no file behind. Not cached: what is downloaded is kept
    /// where it is put.
    pub fn download(&self, url: &str, to: &Path) -> Result<(), SourceError> {
        let failed = |reason: String| SourceError::Web {
            url: url.to_string(),
            reason,
        };
        if !url.starts_with("https://") {
            return Err(failed("only https:// addresses are downloaded".to_string()));
        }
        let real = self.real_path(to);
        if let Some(dir) = real.parent() {
            fs::create_dir_all(dir).map_err(|e| SourceError::io(to, e))?;
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&real)
            .map_err(|e| SourceError::io(to, e))?;
        let answer = self.web().download(url, &mut file).and_then(|status| match status {
            200 => file.flush().map_err(|e| e.to_string()),
            status => Err(format!("the site answered HTTP {status}")),
        });
        if let Err(reason) = answer {
            let _ = fs::remove_file(&real);
            return Err(failed(reason));
        }
        Ok(())
    }
}

/// When a site's limit resets, if this answer says it is used up: `x-ratelimit-remaining: 0` with
/// `x-ratelimit-reset` (seconds since the epoch), or a `429` with `retry-after` (seconds; an hour without it).
fn limit_until(response: &WebResponse) -> Option<i64> {
    let reset = response
        .header("x-ratelimit-reset")
        .and_then(|v| v.trim().parse::<i64>().ok());
    if response.header("x-ratelimit-remaining").map(str::trim) == Some("0") {
        return Some(reset.unwrap_or_else(|| unix_now() + 3600));
    }
    if response.status == 429 {
        let after = response
            .header("retry-after")
            .and_then(|v| v.trim().parse::<i64>().ok());
        return Some(unix_now() + after.unwrap_or(3600));
    }
    None
}

fn limit_reached(site: &str, until: i64) -> String {
    format!(
        "{site} limits how often it may be asked, and the limit is used up until {} UTC",
        utc_timestamp(until).replace('T', " ")
    )
}

/// Where answers and limits are kept.
fn web_dir(host: &Host) -> PathBuf {
    host.cache_home().join("housekeeper/web")
}

fn hash(url: &str) -> String {
    Sha256::digest(url.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::unix_now;
    use crate::testing::{FakeRunner, FakeWeb, Fixture};

    const URL: &str = "https://pypi.org/pypi/black/json";

    #[test]
    fn an_answer_is_kept_with_its_etag_and_asked_again_with_it() {
        let fixture = Fixture::new();
        let mut first = WebResponse::ok("{\"v\": 1}");
        first.headers.push(("etag".into(), "\"abc\"".into()));
        let host = fixture.host_with_web(FakeRunner::new(), FakeWeb::new().respond_with(URL, first));
        assert_eq!(host.fetch(URL).unwrap(), Fetched::Found("{\"v\": 1}".into()));

        // The site says it has not changed: the kept answer, asked for with the ETag.
        let web = Arc::new(FakeWeb::new().respond_with(
            URL,
            WebResponse {
                status: 304,
                ..WebResponse::default()
            },
        ));
        let host = fixture.host(FakeRunner::new()).with_web(web.clone());
        assert_eq!(host.fetch(URL).unwrap(), Fetched::Found("{\"v\": 1}".into()));
        assert_eq!(web.calls(), [format!("{URL} if-none-match=\"abc\"")]);

        let host = fixture.host_with_web(
            FakeRunner::new(),
            FakeWeb::new().respond_with(
                "https://pypi.org/pypi/nothing/json",
                WebResponse {
                    status: 404,
                    ..WebResponse::default()
                },
            ),
        );
        assert_eq!(
            host.fetch("https://pypi.org/pypi/nothing/json").unwrap(),
            Fetched::Missing
        );
        assert!(host.fetch("http://pypi.org/pypi/black/json").is_err());
    }

    #[test]
    fn the_start_of_a_file_is_asked_for_with_a_range_and_cut_when_the_whole_comes() {
        let fixture = Fixture::new();
        let url = "https://example.org/App.AppImage.zsync";
        let web = Arc::new(FakeWeb::new().respond(url, "zsync: 0.6.2\nSHA-1: abc\n\nblocks"));
        let host = fixture.host(FakeRunner::new()).with_web(web.clone());
        assert_eq!(
            host.fetch_start(url, 24).unwrap(),
            Fetched::Found("zsync: 0.6.2\nSHA-1: abc\n".into())
        );
        assert_eq!(web.calls(), [format!("{url} range=bytes=0-23")]);
    }

    #[test]
    fn a_used_up_limit_stops_lookups_to_that_site_until_it_resets() {
        let fixture = Fixture::new();
        let url = "https://api.github.com/repos/oven-sh/bun/releases/latest";
        let reset = unix_now() + 1800;
        let limited = WebResponse {
            status: 403,
            headers: vec![
                ("x-ratelimit-remaining".into(), "0".into()),
                ("x-ratelimit-reset".into(), reset.to_string()),
            ],
            body: "{\"message\": \"API rate limit exceeded\"}".into(),
        };
        let web = Arc::new(FakeWeb::new().respond_with(url, limited));
        let host = fixture.host(FakeRunner::new()).with_web(web.clone());
        let error = host.fetch(url).unwrap_err().to_string();
        assert!(error.contains("api.github.com limits how often"), "{error}");
        // Not asked again before the reset.
        let error = host.fetch(url).unwrap_err().to_string();
        assert!(error.contains(&utc_timestamp(reset).replace('T', " ")), "{error}");
        assert_eq!(web.calls().len(), 1);
    }
}
