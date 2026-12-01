//! The differential harness's wire to the pretend world (`test/differential/README.md`, "The wire"), shared
//! by every source's harness runs and the desktop's tests.

use crate::clock::Clock;
use crate::http::transport::{FailReason, NetworkError, Redirect, Request, Response, Transport};
use std::sync::Arc;

/// The harness's wire (`test/differential/README.md`, "The wire") over a transport that already routes every
/// request to the loopback world with `x-pretend-host` (`HttpTransport::pretend`): each request also says the
/// engine's clock, whether redirects are followed (the world follows them; never this side, since a
/// `location` names the real host) and its timeout; a 599 with `x-pretend-network-error` is no answer at all.
pub struct PretendWire {
    inner: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
}

impl PretendWire {
    pub fn new(inner: Arc<dyn Transport>, clock: Arc<dyn Clock>) -> Self {
        Self { inner, clock }
    }
}

impl Transport for PretendWire {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let mut wired = request.clone();
        wired
            .headers
            .push(("x-pretend-now".into(), self.clock.now().to_string()));
        let follow = if request.redirect == Redirect::Manual {
            "manual"
        } else {
            "follow"
        };
        wired
            .headers
            .push(("x-pretend-redirect".into(), follow.into()));
        if let Some(timeout) = request.timeout_ms {
            wired
                .headers
                .push(("x-pretend-timeout-ms".into(), timeout.to_string()));
        }
        wired.redirect = Redirect::Manual;
        let mut response = self.inner.request(&wired)?;
        if response.status == 599
            && let Some(kind) = response.headers.get("x-pretend-network-error")
        {
            let reason = match kind.as_str() {
                "offline" => FailReason::Offline,
                "timeout" => FailReason::Timeout,
                _ => FailReason::Failed,
            };
            return Err(NetworkError::new(reason, response.body));
        }
        if let Some(url) = response.headers.get("x-pretend-url") {
            response.url = url.clone();
        }
        Ok(response)
    }
}
