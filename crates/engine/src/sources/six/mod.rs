//! SIX as a source (`src/engine/sources/six`, #76): the `khongguan` cookie as the session; a redirect to
//! /login ends it. Pages are read at human pace, one at a time, through one client that every SIX reader
//! shares, "Tandai Hadir" during class too.

pub mod attendance;
pub mod check_in;
pub mod client;
pub mod dates;
pub mod differential;
pub mod feeds;
pub mod gate;
pub mod html;
pub mod pages;
pub mod readers;
pub mod records;
pub mod signin;
pub mod status;
pub mod timetable;

use crate::errors::{EngineError, ErrorKind};
use crate::sources::source::{Datasets, Source, SourceContext};
use client::{Known, SIX_HOST, SixClient};
use edunex_core::models::SourceId;
use edunex_core::models::datasets as ds;
use pages::{SixIdentity, SixPages};
use serde_json::Value;
use std::sync::Arc;

/// The session: the Cookie header that carries it ("khongguan=…").
fn cookie_of(session: &Value) -> Option<&str> {
    session.get("cookie")?.as_str().filter(|c| !c.is_empty())
}

pub struct Six;

impl Source for Six {
    fn id(&self) -> SourceId {
        SourceId::Six
    }

    fn needs_session(&self) -> bool {
        true
    }

    fn session_ok(&self, session: &Value) -> bool {
        cookie_of(session).is_some()
    }

    fn liveness(&self) -> Option<&'static str> {
        Some("six.status")
    }

    fn start(
        &self,
        context: Arc<dyn SourceContext>,
        session: &Value,
        resumed: bool,
    ) -> Result<(), EngineError> {
        let Some(cookie) = cookie_of(session) else {
            return Err(EngineError::new(ErrorKind::Rejected, "Not a SIX session"));
        };
        // Opened again with this session's data: the Student's NIM is known, so the first page read is their
        // status, not SIX's home page to find it. After a sign-in it may be another Student's.
        let saved = if resumed {
            context.get::<ds::SixStudent>()
        } else {
            None
        };
        let known = saved.map(|s| SixIdentity {
            nim: s.nim,
            student_id: s.student_id,
            term: s.term,
        });
        let client = SixClient::new(
            context.transport(),
            context.clock(),
            cookie,
            &context.user_agent(),
            context.pace(SIX_HOST),
            Arc::new(Known::new(known)),
        );
        // One client, so every SIX page (status, timetable, records) waits in the same line.
        feeds::register_six_feeds(&context, &client);
        let pages: Arc<dyn SixPages> = Arc::new(client);
        records::register_six_record_feeds(&context, &pages);
        check_in::register_six_check_in_feed(&context, &pages);
        Ok(())
    }

    fn action(
        &self,
        name: &str,
        context: Arc<dyn SourceContext>,
        _session: &Value,
        input: &Value,
    ) -> Option<Result<Value, EngineError>> {
        match name {
            // The app's SIX window saw the Student press something in a class's popup ({ meetingId }).
            "checkInPressed" => Some((|| {
                let meeting = input
                    .get("meetingId")
                    .and_then(Value::as_str)
                    .filter(|id| {
                        (1..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())
                    })
                    .ok_or_else(|| EngineError::new(ErrorKind::Rejected, "Not a SIX meeting"))?;
                check_in::check_in_pressed(&*context, meeting)?;
                Ok(Value::Object(Default::default()))
            })()),
            _ => None,
        }
    }
}
