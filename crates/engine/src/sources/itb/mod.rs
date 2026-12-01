//! ITB's public pages as a source (#84, `src/engine/sources/itb`): the academic calendar and SIX's public
//! course catalog. No sign-in; fetched politely and kept for days.

pub mod calendar;
pub mod catalog;
pub mod catalog_pages;
pub mod client;
pub mod differential;
pub mod ics;
pub mod zone;

use crate::errors::EngineError;
use crate::sources::source::{Source, SourceContext};
use edunex_core::models::SourceId;
use serde_json::Value;
use std::sync::Arc;

pub struct Itb;

impl Source for Itb {
    fn id(&self) -> SourceId {
        SourceId::Itb
    }

    fn needs_session(&self) -> bool {
        false
    }

    fn session_ok(&self, _session: &Value) -> bool {
        true
    }

    fn liveness(&self) -> Option<&'static str> {
        None
    }

    fn start(
        &self,
        context: Arc<dyn SourceContext>,
        _session: &Value,
        _resumed: bool,
    ) -> Result<(), EngineError> {
        calendar::register_calendar_feed(&context);
        catalog::register_catalog_feed(&context);
        Ok(())
    }
}
