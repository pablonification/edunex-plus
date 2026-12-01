//! Edunex as a source (`src/engine/sources/edunex`): a Bearer-token session, /login/me as the liveness
//! check, and each area's feeds (who is signed in and the term's courses, the Tasks and the threads under
//! the Student's answers, each course's pages, the notification signal) and actions (handing a Task in,
//! writing under an answer). Every read of Edunex's API waits in one line, two at a time.

pub mod answer_html;
pub mod client;
pub mod course_page;
pub mod differential;
pub mod dom;
pub mod feeds;
pub mod hand_in;
pub mod instructions_text;
pub mod notifications;
pub mod schema;
pub mod shared;
pub mod signin;
pub mod task_records;
pub mod task_threads;
pub mod tasks;
pub mod times;

use crate::errors::{EngineError, ErrorKind};
use crate::sources::source::{Source, SourceContext};
use client::{EdunexClient, edunex_line};
use edunex_core::models::SourceId;
use feeds::EdunexUser;
use serde_json::Value;
use std::sync::Arc;

/// The session: the access token read after sign-in (`EdunexSession`, a non-empty string).
fn token_of(session: &Value) -> Option<&str> {
    session.get("token")?.as_str().filter(|t| !t.is_empty())
}

pub struct Edunex;

impl Source for Edunex {
    fn id(&self) -> SourceId {
        SourceId::Edunex
    }

    fn needs_session(&self) -> bool {
        true
    }

    fn session_ok(&self, session: &Value) -> bool {
        token_of(session).is_some()
    }

    fn liveness(&self) -> Option<&'static str> {
        Some("edunex.account")
    }

    fn start(
        &self,
        context: Arc<dyn SourceContext>,
        session: &Value,
        _resumed: bool,
    ) -> Result<(), EngineError> {
        let Some(token) = token_of(session) else {
            return Err(EngineError::new(
                ErrorKind::Rejected,
                "Not an Edunex session",
            ));
        };
        let client = EdunexClient::new(
            context.transport(),
            token,
            &context.user_agent(),
            Some(edunex_line(&*context)),
            false,
        );
        // Who is signed in, read once by the account feed for the notification feed too.
        let user = Arc::new(EdunexUser::default());
        feeds::register_core_feeds(&context, &client, &user);
        tasks::register_task_feeds(&context, &client);
        task_threads::register_thread_feed(&context, &client);
        course_page::register_course_page_feeds(&context, &client);
        notifications::register_notification_feed(&context, &client, &user);
        Ok(())
    }

    fn action(
        &self,
        name: &str,
        context: Arc<dyn SourceContext>,
        session: &Value,
        input: &Value,
    ) -> Option<Result<Value, EngineError>> {
        let Some(token) = token_of(session) else {
            return Some(Err(EngineError::new(
                ErrorKind::Unauthorized,
                "Not signed in to Edunex",
            )));
        };
        hand_in::act(name, &*context, token, input)
    }
}
