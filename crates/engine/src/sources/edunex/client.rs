//! Talks to Edunex's API (api-edunex.cognisia.id) (`edunex/client.ts`). Every answer is checked against a
//! [`Schema`]: a shape the app doesn't know is "Edunex changed something", never an empty screen. An answer
//! that came empty or stopped partway is a dropped connection (#384), and the network's own sign-in page
//! answering for Edunex is no connection yet (#387).

use super::schema::Schema;
use crate::errors::{EngineError, ErrorKind};
use crate::http::network_sign_in::{away_to, refreshes_away};
use crate::http::pace::{Line, Place};
use crate::http::transport::{FailReason, Request, Response, Transport};
use crate::sources::source::{FeedRead, Noting, SourceContext};
use serde_json::Value;
use std::sync::Arc;

pub const EDUNEX_API: &str = "https://api-edunex.cognisia.id";
pub const EDUNEX_HOST: &str = "api-edunex.cognisia.id";
pub const TIMEOUT_MS: u64 = 15_000;

/// Edunex's line: every request to its API, the feeds' and the Student's, two at a time.
pub fn edunex_line(context: &dyn SourceContext) -> Line {
    context.pace(EDUNEX_HOST)
}

/// `URLSearchParams`' way of writing a query value: letters, digits and `*-._` as they are, a space as
/// "+", every other byte as %XX.
pub fn form_encode(text: &str, out: &mut String) {
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(HEX[usize::from(byte >> 4)] as char);
                out.push(HEX[usize::from(byte & 15)] as char);
            }
        }
    }
}

/// `new URL(path, EDUNEX_API)` with each query value set in order.
pub fn api_url(path: &str, query: &[(&str, String)]) -> String {
    let mut url = String::with_capacity(EDUNEX_API.len() + path.len() + 16 * query.len());
    url.push_str(EDUNEX_API);
    url.push_str(path);
    for (at, (key, value)) in query.iter().enumerate() {
        url.push(if at == 0 { '?' } else { '&' });
        form_encode(key, &mut url);
        url.push('=');
        form_encode(value, &mut url);
    }
    url
}

/// An answer that came empty, or stopped partway (#384): taken as a timeout is.
fn cut_short(path: &str, empty: bool) -> EngineError {
    EngineError::unreachable(format!(
        "Edunex's answer for {path} came {}",
        if empty { "empty" } else { "cut short" }
    ))
}

/// JSON that opens an object or a list and stops before closing it (or inside a string): the rest never came.
pub fn stops_partway(body: &str) -> bool {
    let text = crate::html::js_trim(body);
    if !text.starts_with(['{', '[']) {
        return false;
    }
    let mut depth: i64 = 0;
    let mut in_string = false;
    let mut escaped = false;
    for c in text.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if c == '{' || c == '[' {
            depth += 1;
        } else if c == '}' || c == ']' {
            depth -= 1;
        }
    }
    in_string || depth > 0
}

/// `read`: an answer as the app takes it, by its status, then its body against `schema`.
pub fn read(path: &str, status: u16, body: &str, schema: &Schema) -> Result<Value, EngineError> {
    if status == 401 {
        return Err(EngineError::new(
            ErrorKind::Unauthorized,
            format!("Edunex refused {path}"),
        ));
    }
    if status == 429 || status >= 500 {
        return Err(EngineError::new(
            ErrorKind::Offline,
            format!("Edunex answered {status}"),
        ));
    }
    if status >= 400 {
        return Err(EngineError::new(
            ErrorKind::Failed,
            format!("Edunex answered {status} for {path}"),
        ));
    }
    if crate::html::js_trim(body).is_empty() {
        return Err(cut_short(path, true));
    }
    let data: Value = match serde_json::from_str(body) {
        Ok(data) => data,
        Err(_) if stops_partway(body) => return Err(cut_short(path, false)),
        Err(_) => {
            return Err(EngineError::new(
                ErrorKind::VendorChanged,
                format!("Edunex sent something other than data for {path}"),
            ));
        }
    };
    schema.parse(&data).map_err(|issue| {
        EngineError::new(
            ErrorKind::VendorChanged,
            format!("{path}: {}", issue.describe()),
        )
    })
}

/// A failed read with the answer it came from, when one came (TS's `AnswerError`).
#[derive(Debug, Clone)]
pub struct Failure {
    pub error: EngineError,
    pub body: Option<String>,
}

impl From<Failure> for EngineError {
    fn from(failure: Failure) -> Self {
        failure.error
    }
}

#[derive(Clone)]
pub struct EdunexClient {
    transport: Arc<dyn Transport>,
    token: Arc<str>,
    user_agent: Arc<str>,
    /// Edunex's line, shared by every feed and action; none in a test that reads one answer.
    line: Option<Line>,
    /// Its requests go before the feeds' waiting ones: the Student is waiting on them.
    first: bool,
}

impl EdunexClient {
    pub fn new(
        transport: Arc<dyn Transport>,
        token: &str,
        user_agent: &str,
        line: Option<Line>,
        first: bool,
    ) -> Self {
        Self {
            transport,
            token: token.into(),
            user_agent: user_agent.into(),
            line,
            first,
        }
    }

    /// This client for one feed run: its answers noted for that run's report.
    pub fn noted(&self, read: Arc<dyn FeedRead>) -> EdunexClient {
        EdunexClient {
            transport: Arc::new(Noting::new(self.transport.clone(), read)),
            ..self.clone()
        }
    }

    pub fn transport(&self) -> &Arc<dyn Transport> {
        &self.transport
    }

    /// `get(path, query, schema, place)`: the answer, as `schema` reads it.
    pub fn get(
        &self,
        path: &str,
        query: &[(&str, String)],
        schema: &Schema,
        place: Place,
    ) -> Result<Value, EngineError> {
        self.get_answer(path, query, schema, place)
            .map_err(EngineError::from)
    }

    /// As [`EdunexClient::get`], with the answer's body kept on a failure to read it.
    pub fn get_answer(
        &self,
        path: &str,
        query: &[(&str, String)],
        schema: &Schema,
        place: Place,
    ) -> Result<Value, Failure> {
        let url = api_url(path, query);
        let mut request = Request::get(url.clone())
            .header("authorization", format!("Bearer {}", self.token))
            .header("accept", "application/json")
            .header("user-agent", &*self.user_agent);
        request.timeout_ms = Some(TIMEOUT_MS);
        // Whether this request itself got no answer (not one the line gave up on for another's).
        let unanswered = std::cell::Cell::new(false);
        let ask = || {
            self.transport.request(&request).map_err(|error| {
                unanswered.set(true);
                EngineError::unreachable(if error.reason == FailReason::Timeout {
                    "Edunex didn't answer in time"
                } else {
                    "Edunex is unreachable"
                })
            })
        };
        let place = if self.first { Place::First } else { place };
        let sent = match &self.line {
            Some(line) => line.turn(place, ask),
            None => ask(),
        };
        let response: Response = match sent {
            Ok(response) => response,
            Err(error) => {
                if unanswered.get()
                    && let Some(line) = &self.line
                {
                    line.give_up(error.clone());
                }
                return Err(Failure { error, body: None });
            }
        };
        answer(path, &url, &response, schema)
    }
}

/// An answer to a GET of `url` (for `path`) as the client takes it: data as `schema` reads it, or why not,
/// with the body kept for the caller.
pub fn answer(
    path: &str,
    url: &str,
    response: &Response,
    schema: &Schema,
) -> Result<Value, Failure> {
    match read(path, response.status, &response.body, schema) {
        Ok(value) => Ok(value),
        Err(error) => {
            // Not data, because the network's own sign-in answered for Edunex (#387): a page that sends the
            // browser there, or a redirect there the network stack followed. Only for an answer that isn't
            // JSON at all.
            let data = crate::html::js_trim(&response.body).starts_with(['[', '{']);
            if error.is(ErrorKind::VendorChanged) && !data {
                let gate = refreshes_away(&response.body, url, true)
                    .or_else(|| away_to(Some(&response.url), url, true));
                if let Some(gate) = gate {
                    return Err(Failure {
                        error: EngineError::unreachable(format!(
                            "The network's sign-in ({gate}) answered for Edunex"
                        )),
                        body: Some(response.body.clone()),
                    });
                }
            }
            Err(Failure {
                error,
                body: Some(response.body.clone()),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::edunex::schema::Schema;

    fn kind_of(body: &str) -> String {
        match read("/course/x", 200, body, &Schema::Unknown) {
            Ok(_) => "data".into(),
            Err(error) => format!("{:?}", error.kind),
        }
    }

    // test/engine/edunex-answers.test.ts
    #[test]
    fn an_answer_cut_short_is_a_dropped_connection() {
        for body in [
            "",
            "  \n",
            r#"{"data":{"attributes":{"na"#,
            r#"[{"id":1},{"id":"#,
            r#"{"name":"a } b", "x":"#,
            r#"{"name":"say \"hi"#,
            r#"{"name":"C:\\"#,
        ] {
            assert_eq!(kind_of(body), "Offline", "{body}");
        }
        for body in [
            "<!DOCTYPE html><html><body>Maintenance</body></html>",
            r#""abc"#,
            r#"{"a":1}}"#,
            r#"{"a":[1]]}"#,
        ] {
            assert_eq!(kind_of(body), "VendorChanged", "{body}");
        }
        assert_eq!(kind_of(r#"{"name":"a } { [ b","list":[1,2]}"#), "data");
    }

    #[test]
    fn writes_the_query_as_url_search_params_does() {
        assert_eq!(
            api_url(
                "/course/contents/",
                &[
                    (
                        "filter[contentable_type][is]",
                        "App\\Models\\Courses".into()
                    ),
                    ("filter[course_id][in]", "1,2".into()),
                    ("filter[end_at][gte]", "2026-11-09 08:12:00".into()),
                ]
            ),
            "https://api-edunex.cognisia.id/course/contents/?filter%5Bcontentable_type%5D%5Bis%5D=App%5CModels%5CCourses&filter%5Bcourse_id%5D%5Bin%5D=1%2C2&filter%5Bend_at%5D%5Bgte%5D=2026-11-09+08%3A12%3A00"
        );
        assert_eq!(
            api_url("/login/me", &[]),
            "https://api-edunex.cognisia.id/login/me"
        );
    }
}
