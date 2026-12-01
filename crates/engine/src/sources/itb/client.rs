//! Reads ITB's public pages (`itb/client.ts`): no sign-in and no cookies, one request at a time, at least
//! `gap_ms` apart, in the site's shared line when it has one (SIX's catalog shares six.itb.ac.id with the
//! signed-in SIX source). A dropped connection or a busy server is Offline; any other refusal is a page
//! error ([`ClientError::status`]) the caller decides about.

use crate::clock::{Clock, Millis};
use crate::errors::{EngineError, ErrorKind};
use crate::http::network_sign_in::{away_to, refreshes_away};
use crate::http::pace::{Line, Place, RATE_LIMIT_PAUSE_MS};
use crate::http::transport::{FailReason, Request, Transport};
use std::sync::Arc;

pub const TIMEOUT_MS: u64 = 20_000;

/// Why a page didn't come: the error, and the status when the server answered with one (TS's `PageError`).
#[derive(Debug, Clone, PartialEq)]
pub struct ClientError {
    pub status: Option<u16>,
    pub error: EngineError,
}

impl ClientError {
    /// The server answered with an error status: 429 and 5xx are Offline (try later), the rest Failed.
    pub fn page(status: u16, message: String) -> Self {
        let kind = if status == 429 || status >= 500 {
            ErrorKind::Offline
        } else {
            ErrorKind::Failed
        };
        Self {
            status: Some(status),
            error: EngineError::new(kind, message),
        }
    }
}

impl From<EngineError> for ClientError {
    fn from(error: EngineError) -> Self {
        Self {
            status: None,
            error,
        }
    }
}

impl From<ClientError> for EngineError {
    fn from(error: ClientError) -> Self {
        error.error
    }
}

/// JavaScript's `new URL(url).pathname`.
fn pathname(url: &str) -> String {
    url::Url::parse(url).map_or_else(|_| "/".into(), |u| u.path().to_string())
}

#[derive(Clone)]
pub struct PublicClient {
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    user_agent: String,
    /// "SIX", "ITB's calendar": used in messages.
    site: String,
    gap_ms: Millis,
    line: Line,
    /// Its requests let every other request on the site go first.
    background: bool,
}

impl PublicClient {
    pub fn new(
        transport: Arc<dyn Transport>,
        clock: Arc<dyn Clock>,
        user_agent: &str,
        site: &str,
        gap_ms: Millis,
        line: Option<Line>,
        background: bool,
    ) -> Self {
        let line = line.unwrap_or_else(|| Line::new(clock.clone(), 1, 0));
        Self {
            transport,
            clock,
            user_agent: user_agent.into(),
            site: site.into(),
            gap_ms,
            line,
            background,
        }
    }

    /// The text of a page; requests wait their turn and keep the gap. `background`: this one's (the
    /// catalog's pages that don't name the Student's courses), else the client's.
    pub fn text(
        &self,
        url: &str,
        accept: &str,
        background: Option<bool>,
    ) -> Result<String, ClientError> {
        let background = background.unwrap_or(self.background);
        // The catalog's pages that name the Student's courses go behind the Student's own SIX pages, the rest
        // behind those.
        let place = if background {
            Place::Background
        } else if self.background {
            Place::Behind
        } else {
            Place::Normal
        };
        let mut failed = None;
        let result = self.line.turn(place, || match self.fetch(url, accept) {
            Ok(text) => Ok(text),
            Err(error) => {
                let engine = error.error.clone();
                failed = Some(error);
                Err(engine)
            }
        });
        result.map_err(|error| failed.unwrap_or_else(|| error.into()))
    }

    fn fetch(&self, url: &str, accept: &str) -> Result<String, ClientError> {
        if self.line.paused() {
            return Err(ClientError::page(
                429,
                format!("{} asked to be left alone for now", self.site),
            ));
        }
        self.line.gap(self.gap_ms);
        let mut request = Request::get(url)
            .header("accept", accept)
            .header("user-agent", &self.user_agent);
        request.timeout_ms = Some(TIMEOUT_MS);
        let sent = self.transport.request(&request);
        // The gap counts from the end of a request, so a slow answer never shortens it.
        self.line.touch();
        let response = sent.map_err(|error| {
            EngineError::unreachable(if error.reason == FailReason::Timeout {
                format!("{} didn't answer in time", self.site)
            } else {
                format!("{} is unreachable", self.site)
            })
        })?;
        if response.status == 429 {
            self.line.pause(self.clock.now() + RATE_LIMIT_PAUSE_MS);
        }
        if response.status >= 400 {
            return Err(ClientError::page(
                response.status,
                format!(
                    "{} answered {} for {}",
                    self.site,
                    response.status,
                    pathname(url)
                ),
            ));
        }
        // The network's own sign-in answering for the site (#387), with a page that sends the browser there or a
        // redirect there the network stack followed: no connection yet, not the page changing.
        let gate = refreshes_away(&response.body, url, true)
            .or_else(|| away_to(Some(&response.url), url, true));
        if let Some(gate) = gate {
            return Err(EngineError::unreachable(format!(
                "The network's sign-in ({gate}) answered for {}",
                self.site
            ))
            .into());
        }
        Ok(response.body)
    }
}
