//! The state catalogue every screen implements (docs/10 §20.1).
//!
//! A screen that does not implement one of these states is not finished: the
//! catalogue is what the acceptance criteria of §33 assume (U9, U16, U18).

use crate::client::UiError;

/// The state of one screen.
#[derive(Debug, Clone, PartialEq)]
pub enum ScreenState {
    /// The request is in flight.
    Loading,
    /// The answer is empty: nothing to show.
    Empty,
    /// The answer is ready.
    Ready,
    /// The host answered with an error; the message carries no value.
    Error(UiError),
    /// The actor lacks the capability, or the session must be re-authenticated.
    Locked {
        /// What is needed: a capability or a re-authentication.
        needs: String,
    },
    /// A newer answer arrived while this one was being painted (U16).
    Stale {
        /// What is being recomputed.
        what: String,
    },
}

impl ScreenState {
    /// Every state of the catalogue, in the order a screen goes through them.
    pub const ALL: [ScreenState; 6] = [
        ScreenState::Loading,
        ScreenState::Empty,
        ScreenState::Ready,
        ScreenState::Error(UiError::NotConnected(String::new())),
        ScreenState::Locked {
            needs: String::new(),
        },
        ScreenState::Stale {
            what: String::new(),
        },
    ];

    /// The label the bottom bar shows.
    pub fn label(&self) -> &'static str {
        match self {
            ScreenState::Loading => "Loading…",
            ScreenState::Empty => "Nothing to show",
            ScreenState::Ready => "Ready",
            ScreenState::Error(_) => "The host refused",
            ScreenState::Locked { .. } => "Locked",
            ScreenState::Stale { .. } => "Recomputing…",
        }
    }

    /// `true` when the screen must not offer an action that changes state.
    pub fn is_read_only(&self) -> bool {
        !matches!(self, ScreenState::Ready)
    }

    /// The state a screen enters when the host answers.
    pub fn from_answer(answer: Result<serde_json::Value, UiError>, empty: bool) -> ScreenState {
        match answer {
            Err(err) => {
                if err.is_capability_denied() {
                    ScreenState::Locked {
                        needs: "a capability this account does not hold".to_string(),
                    }
                } else {
                    ScreenState::Error(err)
                }
            }
            Ok(_) if empty => ScreenState::Empty,
            Ok(_) => ScreenState::Ready,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_catalogue_has_its_six_states() {
        assert_eq!(ScreenState::ALL.len(), 6);
        let labels: Vec<&str> = ScreenState::ALL.iter().map(ScreenState::label).collect();
        assert_eq!(
            labels,
            vec![
                "Loading…",
                "Nothing to show",
                "Ready",
                "The host refused",
                "Locked",
                "Recomputing…"
            ]
        );
    }

    #[test]
    fn only_a_ready_screen_offers_an_action() {
        assert!(!ScreenState::Ready.is_read_only());
        for state in ScreenState::ALL
            .iter()
            .filter(|s| **s != ScreenState::Ready)
        {
            assert!(state.is_read_only(), "{state:?}");
        }
    }

    #[test]
    fn a_capability_error_locks_the_screen_and_the_rest_is_an_error() {
        let denied = UiError::Rpc {
            code: -32000,
            message: "CAPABILITY_DENIED".to_string(),
            exit_code: 7,
            reason_code: Some("CAPABILITY_DENIED".to_string()),
            reason: Some("CAPABILITY_DENIED".to_string()),
            detail: None,
            failed: serde_json::Value::Null,
        };
        assert!(matches!(
            ScreenState::from_answer(Err(denied), false),
            ScreenState::Locked { .. }
        ));
        assert!(matches!(
            ScreenState::from_answer(Err(UiError::Transport("x".into())), false),
            ScreenState::Error(_)
        ));
        assert_eq!(
            ScreenState::from_answer(Ok(json!({})), true),
            ScreenState::Empty
        );
        assert_eq!(
            ScreenState::from_answer(Ok(json!({"runs": []})), false),
            ScreenState::Ready
        );
    }
}
