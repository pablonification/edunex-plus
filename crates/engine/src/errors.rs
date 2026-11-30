//! A failure the engine understands (`src/engine/errors.ts`): its kind decides the source's status and
//! what the screens say. The kinds are the bridge's (`ErrorKind` in `src/core/contract.ts`).

pub use edunex_core::models::ErrorKind;
use edunex_core::models::{BridgeError, SourceAsks};
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct EngineError {
    pub kind: ErrorKind,
    pub message: String,
    /// Offline only: no answer came at all (no connection, it broke, none in time), so any later answer
    /// from the same source ends it; a refusal (a 5xx or 429 answer) lasts until that call works again.
    pub unreachable: bool,
    /// What else is known (TS's subclasses: `PartChanged`, `ActionNeeded`).
    pub detail: Detail,
}

/// TS's `EngineError` subclasses, as data.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Detail {
    #[default]
    None,
    /// `PartChanged`: SIX changed one part of a page whose rest still read; only that part's datasets
    /// keep their last data, and the source stays live.
    PartChanged,
    /// `ActionNeeded`: the service wants the Student to do this on its own site first.
    ActionNeeded(SourceAsks),
}

impl EngineError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            unreachable: false,
            detail: Detail::None,
        }
    }

    /// An Offline error with no answer at all behind it.
    pub fn unreachable(message: impl Into<String>) -> Self {
        Self {
            unreachable: true,
            ..Self::new(ErrorKind::Offline, message)
        }
    }

    pub fn part_changed(message: impl Into<String>) -> Self {
        Self {
            detail: Detail::PartChanged,
            ..Self::new(ErrorKind::VendorChanged, message)
        }
    }

    pub fn action_needed(asks: SourceAsks, message: impl Into<String>) -> Self {
        Self {
            detail: Detail::ActionNeeded(asks),
            ..Self::new(ErrorKind::ActionNeeded, message)
        }
    }

    /// `isEngineError(error, kind)`.
    pub fn is(&self, kind: ErrorKind) -> bool {
        self.kind == kind
    }

    /// What crosses to the screens: `{ kind, message }`.
    pub fn to_bridge(&self) -> BridgeError {
        BridgeError {
            kind: self.kind,
            message: self.message.clone(),
        }
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for EngineError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crosses_the_bridge_as_kind_and_message() {
        let error = EngineError::action_needed(
            SourceAsks::Datainduk,
            "SIX sends /statusmhs to its datainduk page first",
        );
        assert!(error.is(ErrorKind::ActionNeeded));
        assert_eq!(
            edunex_core::json::to_string(&error.to_bridge()).unwrap(),
            r#"{"kind":"ActionNeeded","message":"SIX sends /statusmhs to its datainduk page first"}"#
        );
        assert!(EngineError::unreachable("SIX is unreachable").unreachable);
        assert_eq!(
            EngineError::part_changed("x").kind,
            ErrorKind::VendorChanged
        );
    }
}
