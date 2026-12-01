//! The maintainer's report relay (`report/relay.ts`, ADR 0014): where "Kirim", and the app by itself when the
//! Student said so, posts a problem report, and then the Student's note on it. Requests go out through the
//! engine's own transport, so the write wall refuses the real relay in every build but a release's.

use crate::http::transport::{Method, Request, Transport};
use edunex_core::models::{Lang, ProblemReport, ReportIssue};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;

/// What a post carries: the report scrubbed already, the computer's system, the language, how it went, the note.
#[derive(Debug, Clone, Serialize)]
pub struct Envelope<'a> {
    pub envelope: u8,
    pub report: &'a ProblemReport,
    pub os: String,
    pub lang: Lang,
    pub how: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone)]
pub struct Relay {
    /// Its address, https, without a trailing slash.
    pub base: String,
    pub transport: Arc<dyn Transport>,
    pub user_agent: String,
}

/// The most the relay takes in one post.
const MAX_BODY: usize = 3 * 1024 * 1024;
const TIMEOUT_MS: u64 = 30_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Invalid,
    TooBig,
    Personal,
}

impl Refusal {
    pub fn word(self) -> &'static str {
        match self {
            Self::Invalid => "invalid",
            Self::TooBig => "too-big",
            Self::Personal => "personal",
        }
    }
}

/// How a post went.
#[derive(Debug, Clone, PartialEq)]
pub enum Posted {
    /// Filed: its id there, the token for the Student's story, its public issue, and whether it was there before.
    Filed {
        id: String,
        note_token: String,
        issue: Option<ReportIssue>,
        duplicate: bool,
    },
    /// The relay kept it and files it itself later.
    Stored,
    /// Not taken, and posting it again won't change that.
    Refused { reason: Refusal, found: Vec<String> },
    /// Not now: no answer at all (offline), or the relay asked to wait (`after`, ms).
    Later { offline: bool, after: Option<f64> },
}

/// The relay's address as the app may use it: https, nothing after the host and path. None: no relay.
pub fn relay_base(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(format!(
        "{}{}",
        url.origin().ascii_serialization(),
        url.path().trim_end_matches('/')
    ))
}

pub fn post_report(relay: &Relay, envelope: &Envelope<'_>) -> Posted {
    let body = edunex_core::json::to_string(envelope).unwrap_or_default();
    if body.len() > MAX_BODY {
        return Posted::Refused {
            reason: Refusal::TooBig,
            found: Vec::new(),
        };
    }
    let Some(answer) = post(relay, "/v1/reports", body, None) else {
        return Posted::Later {
            offline: true,
            after: None,
        };
    };
    if answer.status == 201 {
        return filed(&answer.body).unwrap_or(Posted::Stored);
    }
    otherwise(&answer)
}

fn filed(body: &str) -> Option<Posted> {
    let value: Value = serde_json::from_str(body).ok()?;
    let id = value
        .get("id")?
        .as_str()
        .filter(|s| (1..=100).contains(&s.chars().count()))?;
    let token = value
        .get("noteToken")?
        .as_str()
        .filter(|s| (1..=500).contains(&s.chars().count()))?;
    let issue = match value.get("issue")? {
        Value::Null => None,
        other => Some(serde_json::from_value::<ReportIssue>(other.clone()).ok()?),
    };
    let duplicate = value.get("duplicate")?.as_bool()?;
    // `seen`: an integer.
    value.get("seen")?.as_f64().filter(|n| n.fract() == 0.0)?;
    Some(Posted::Filed {
        id: id.into(),
        note_token: token.into(),
        issue,
        duplicate,
    })
}

/// How a note went.
#[derive(Debug, Clone, PartialEq)]
pub enum NoteAnswer {
    Added,
    Refused { reason: Refusal, found: Vec<String> },
    Later { offline: bool, after: Option<f64> },
    Gone,
}

pub fn post_note(relay: &Relay, id: &str, token: &str, note: &str) -> NoteAnswer {
    let path = format!(
        "/v1/reports/{}/note",
        crate::alerts::phone::encode_component(id)
    );
    let body =
        edunex_core::json::to_string(&serde_json::json!({ "note": note })).unwrap_or_default();
    let Some(answer) = post(relay, &path, body, Some(token)) else {
        return NoteAnswer::Later {
            offline: true,
            after: None,
        };
    };
    match answer.status {
        200 => NoteAnswer::Added,
        401 | 404 => NoteAnswer::Gone,
        _ => match otherwise(&answer) {
            Posted::Stored => NoteAnswer::Later {
                offline: false,
                after: None,
            },
            Posted::Refused { reason, found } => NoteAnswer::Refused { reason, found },
            Posted::Later { offline, after } => NoteAnswer::Later { offline, after },
            Posted::Filed { .. } => NoteAnswer::Added,
        },
    }
}

struct Answer {
    status: u16,
    body: String,
    retry_after: Option<String>,
}

/// Any answer but a success: refused for good only for what the relay says is wrong with the report.
fn otherwise(answer: &Answer) -> Posted {
    let refusal: Option<Value> = serde_json::from_str(&answer.body)
        .ok()
        .filter(|v: &Value| v.get("error").is_some_and(Value::is_string));
    let found: Vec<String> = refusal
        .as_ref()
        .and_then(|r| r.get("found"))
        .and_then(Value::as_array)
        .map(|f| {
            f.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let error = refusal
        .as_ref()
        .and_then(|r| r.get("error"))
        .and_then(Value::as_str);
    match answer.status {
        503 if error == Some("later") => Posted::Stored,
        400 => Posted::Refused {
            reason: Refusal::Invalid,
            found,
        },
        413 => Posted::Refused {
            reason: Refusal::TooBig,
            found,
        },
        422 => Posted::Refused {
            reason: Refusal::Personal,
            found,
        },
        status => {
            let seconds: f64 = answer
                .retry_after
                .as_deref()
                .map(|s| {
                    crate::alerts::shared::js::trim(s)
                        .parse()
                        .unwrap_or(f64::NAN)
                })
                .unwrap_or(f64::NAN);
            Posted::Later {
                offline: false,
                after: (status == 429 && seconds.is_finite() && seconds > 0.0)
                    .then_some(seconds * 1000.0),
            }
        }
    }
}

fn post(relay: &Relay, path: &str, body: String, token: Option<&str>) -> Option<Answer> {
    let mut request = Request::new(Method::Post, format!("{}{path}", relay.base))
        .header("content-type", "application/json")
        .header("accept", "application/json")
        .header("user-agent", &relay.user_agent)
        .body(body.into_bytes());
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    request.timeout_ms = Some(TIMEOUT_MS);
    // No answer at all (offline, or the write wall stopped it): later.
    let response = relay.transport.request(&request).ok()?;
    Some(Answer {
        status: response.status,
        body: response.body,
        retry_after: response.headers.get("retry-after").cloned(),
    })
}
