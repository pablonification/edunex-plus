//! The engine's only door to the network (`src/engine/http/transport.ts`), blocking: each site's worker
//! thread sends one request at a time (ADR 0019). [`HttpTransport`] sends through a [`Network`] (ureq over
//! rustls in the app), after two steps:
//!
//! - **Routing for tests.** Built with [`HttpTransport::pretend`], every request goes to the pretend world
//!   on loopback instead, with the real host in `x-pretend-host` and the original path and query.
//! - **The write wall.** Without the `real-writes` feature, a request that would leave this computer is
//!   refused before it's sent unless it only reads: a GET or HEAD, or one listed in [`super::reads`].
//!   Loopback (the pretend world) takes anything.

use super::reads;
use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Head => "HEAD",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Patch => "PATCH",
            Method::Delete => "DELETE",
        }
    }
}

/// Whether redirects are followed, or returned as they are (SIX ends a session by redirecting to /login).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Redirect {
    #[default]
    Follow,
    Manual,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    pub redirect: Redirect,
    /// Give up after this long; the engine always sets one.
    pub timeout_ms: Option<u64>,
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: None,
            redirect: Redirect::Follow,
            timeout_ms: None,
        }
    }

    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = Some(body.into());
        self
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub status: u16,
    /// Header names in lower case.
    pub headers: BTreeMap<String, String>,
    pub body: String,
    /// The final URL, after any followed redirects.
    pub url: String,
}

/// Why a request got no answer (TS's `NetworkError` reasons), or wasn't sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailReason {
    Offline,
    Timeout,
    Failed,
    /// The write wall stopped it: nothing left this computer.
    Refused,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NetworkError {
    pub reason: FailReason,
    pub message: String,
}

impl NetworkError {
    pub fn new(reason: FailReason, message: impl Into<String>) -> Self {
        Self {
            reason,
            message: message.into(),
        }
    }
}

impl fmt::Display for NetworkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.reason, self.message)
    }
}

impl std::error::Error for NetworkError {}

/// What the engine sends requests through.
pub trait Transport: Send + Sync {
    fn request(&self, request: &Request) -> Result<Response, NetworkError>;
}

/// What actually sends bytes; a test can stand in a recording one.
pub trait Network: Send + Sync {
    fn send(&self, request: &Request) -> Result<Response, NetworkError>;
}

/// A URL's parts the transport needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    /// Path and query, "/" at least.
    pub path_and_query: String,
}

impl Target {
    pub fn parse(url: &str) -> Option<Self> {
        let uri: ureq::http::Uri = url.parse().ok()?;
        Some(Self {
            scheme: uri.scheme_str()?.to_ascii_lowercase(),
            host: uri
                .host()?
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_ascii_lowercase(),
            port: uri.port_u16(),
            path_and_query: uri
                .path_and_query()
                .map_or("/".into(), |p| p.as_str().to_string()),
        })
    }

    pub fn path(&self) -> &str {
        self.path_and_query.split('?').next().unwrap_or("/")
    }

    /// This computer: where the pretend world runs.
    pub fn is_loopback(&self) -> bool {
        self.host == "localhost"
            || self
                .host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback())
    }
}

/// The header that tells the pretend world which real host a request was for.
pub const PRETEND_HOST: &str = "x-pretend-host";

/// Whether this build lets writes reach real hosts.
pub const REAL_WRITES: bool = cfg!(feature = "real-writes");

/// The write wall's verdict on a request about to be sent (after routing).
pub fn wall(request: &Request) -> Result<(), NetworkError> {
    let Some(target) = Target::parse(&request.url) else {
        return Err(NetworkError::new(
            FailReason::Failed,
            format!("not a URL: {}", request.url),
        ));
    };
    if REAL_WRITES
        || target.is_loopback()
        || reads::is_read(request.method.as_str(), &target.host, target.path())
    {
        return Ok(());
    }
    Err(NetworkError::new(
        FailReason::Refused,
        format!(
            "{} {}{} refused: this build sends no writes (feature real-writes is off)",
            request.method.as_str(),
            target.host,
            target.path()
        ),
    ))
}

pub struct HttpTransport<N: Network = UreqNetwork> {
    network: N,
    /// The pretend world's base (`http://127.0.0.1:<port>`), when every request goes there.
    pretend: Option<String>,
}

impl HttpTransport<UreqNetwork> {
    /// The real network.
    pub fn new(user_agent: Option<&str>) -> Self {
        Self {
            network: UreqNetwork::new(user_agent),
            pretend: None,
        }
    }

    /// Every request to the pretend world at `base` (`http://127.0.0.1:<port>`).
    pub fn pretend(base: &str) -> Self {
        Self::with_network(UreqNetwork::new(None), Some(base))
    }
}

impl<N: Network> HttpTransport<N> {
    pub fn with_network(network: N, pretend: Option<&str>) -> Self {
        Self {
            network,
            pretend: pretend.map(|base| base.trim_end_matches('/').to_string()),
        }
    }

    /// Where `request` really goes: to the pretend world, with its real host in a header, when routed.
    pub fn route(&self, request: &Request) -> Request {
        let Some(base) = &self.pretend else {
            return request.clone();
        };
        let Some(target) = Target::parse(&request.url) else {
            return request.clone();
        };
        let mut routed = request.clone();
        routed.url = format!("{base}{}", target.path_and_query);
        routed
            .headers
            .retain(|(name, _)| !name.eq_ignore_ascii_case(PRETEND_HOST));
        let host = match target.port {
            Some(port) => format!("{}:{port}", target.host),
            None => target.host.clone(),
        };
        routed.headers.push((PRETEND_HOST.into(), host));
        routed
    }
}

impl<N: Network> Transport for HttpTransport<N> {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        // Not routed: sent as it is, not copied.
        let routed = match self.pretend {
            Some(_) => std::borrow::Cow::Owned(self.route(request)),
            None => std::borrow::Cow::Borrowed(request),
        };
        wall(&routed)?;
        let mut response = self.network.send(&routed)?;
        // Callers compare the final URL with what they asked for (a network sign-in answering for a site):
        // a routed answer speaks of the real site.
        if let (Some(base), Some(asked)) = (&self.pretend, Target::parse(&request.url))
            && let Some(rest) = response.url.strip_prefix(base.as_str())
        {
            let port = asked.port.map(|p| format!(":{p}")).unwrap_or_default();
            response.url = format!("{}://{}{port}{rest}", asked.scheme, asked.host);
        }
        Ok(response)
    }
}

/// ureq over rustls: the app's network.
pub struct UreqNetwork {
    agent: ureq::Agent,
    user_agent: Option<String>,
}

/// The most of an answer read (a SIX page is well under 1 MB; Edunex's largest lists a few).
const MAX_BODY: u64 = 64 * 1024 * 1024;

/// ureq's resolver, but an address that's already an IP (the pretend world's `127.0.0.1`) is used as it is.
/// ureq resolves before every request, even one that reuses a kept connection, and with a time limit set
/// (the engine always sets one) its resolver starts a thread per request to honour it.
#[derive(Debug, Default)]
struct IpFirst(ureq::unversioned::resolver::DefaultResolver);

impl ureq::unversioned::resolver::Resolver for IpFirst {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let literal = uri.host().and_then(|host| {
            host.trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .ok()
        });
        let port = uri.port_u16().or(match uri.scheme_str() {
            Some("http") => Some(80),
            Some("https") => Some(443),
            _ => None,
        });
        match (literal, port) {
            (Some(ip), Some(port)) => {
                let mut addrs = self.empty();
                addrs.push(std::net::SocketAddr::new(ip, port));
                Ok(addrs)
            }
            _ => self.0.resolve(uri, config, timeout),
        }
    }
}

impl UreqNetwork {
    pub fn new(user_agent: Option<&str>) -> Self {
        let config = ureq::Agent::config_builder()
            // A 4xx or 5xx is an answer the engine reads, not an error.
            .http_status_as_error(false)
            .max_redirects_will_error(false)
            .build();
        Self {
            agent: ureq::Agent::with_parts(
                config,
                ureq::unversioned::transport::DefaultConnector::default(),
                IpFirst::default(),
            ),
            user_agent: user_agent.map(String::from),
        }
    }

    /// This request's redirects and time limit.
    fn configure<S: ureq::AsSendBody>(
        &self,
        http: ureq::http::Request<S>,
        request: &Request,
    ) -> ureq::http::Request<S> {
        self.agent
            .configure_request(http)
            .max_redirects(if request.redirect == Redirect::Manual {
                0
            } else {
                10
            })
            .timeout_global(request.timeout_ms.map(Duration::from_millis))
            .allow_non_standard_methods(true)
            .build()
    }

    fn failure(url: &str, error: ureq::Error) -> NetworkError {
        let reason = match &error {
            ureq::Error::Timeout(_) => FailReason::Timeout,
            ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => FailReason::Offline,
            ureq::Error::Io(io)
                if matches!(
                    io.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NetworkUnreachable
                ) =>
            {
                FailReason::Offline
            }
            _ => FailReason::Failed,
        };
        NetworkError::new(reason, format!("{url}: {error}"))
    }
}

impl Network for UreqNetwork {
    fn send(&self, request: &Request) -> Result<Response, NetworkError> {
        use ureq::ResponseExt;
        let mut builder = ureq::http::Request::builder()
            .method(request.method.as_str())
            .uri(&request.url);
        let mut has_agent = false;
        for (name, value) in &request.headers {
            has_agent |= name.eq_ignore_ascii_case("user-agent");
            builder = builder.header(name, value);
        }
        if let (false, Some(agent)) = (has_agent, &self.user_agent) {
            builder = builder.header("user-agent", agent);
        }
        let fail = |error: ureq::Error| Self::failure(&request.url, error);
        let invalid =
            |error: ureq::http::Error| NetworkError::new(FailReason::Failed, error.to_string());
        let sent = match &request.body {
            Some(body) => self
                .agent
                .run(self.configure(builder.body(body.as_slice()).map_err(invalid)?, request)),
            None => self
                .agent
                .run(self.configure(builder.body(()).map_err(invalid)?, request)),
        };
        let mut response = sent.map_err(fail)?;
        let url = response.get_uri().to_string();
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_ascii_lowercase(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        // Bytes, then checked as UTF-8 in one pass (a bad byte read as U+FFFD, as before): ureq's own lossy
        // reading decodes as it goes, which costs more than the rest of a request on a large answer.
        let bytes = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(fail)?;
        let body = String::from_utf8(bytes)
            .unwrap_or_else(|error| String::from_utf8_lossy(error.as_bytes()).into_owned());
        Ok(Response {
            status,
            headers,
            body,
            url,
        })
    }
}
