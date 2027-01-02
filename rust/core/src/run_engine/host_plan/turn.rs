//! Delivery of the opening events for a turn.
use serde::Serialize;

/// The host can wait a bounded number of reactions for text to start.
#[derive(Serialize)]
pub struct Opening {
    until: &'static str,
    turns: u32,
    /// A following item already handed to the adapter is progress during these reads.
    together: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    initial: Option<u32>,
}

/// Delivery and cancellation rules for a direct run.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delivery {
    stopped: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    surface: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    opening: Option<Opening>,
    boundary: &'static str,
    capture: bool,
    refresh: bool,
    filter: bool,
    measure_pinned: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    lookup: Option<Lookup>,
    #[serde(skip_serializing_if = "Option::is_none")]
    question: Option<&'static str>,
}

/// A caller's live catalog advertises schemas separately from tool implementations.
#[derive(Serialize)]
struct Lookup {
    names: bool,
}

impl From<u32> for Delivery {
    fn from(mask: u32) -> Self {
        use super::codes::TurnFacts;
        let TurnFacts {
            inline,
            exact,
            pinned,
            programs,
            source,
            ask,
            scoped,
            disabled,
        } = TurnFacts::from_bits(mask);
        let plan = crate::run_engine::stage_request::CatalogPlan::new(programs, pinned, || pinned, || source);
        let boundary = "text-delta";
        let opening = inline.then_some(Opening {
            until: boundary,
            turns: 20,
            together: &["block-end", "finish"],
            initial: (!exact).then_some(2),
        });
        Self {
            stopped: if inline {
                "agent event consumer stopped"
            } else {
                "turn event consumer stopped"
            },
            surface: inline.then_some("agent-inline"),
            opening,
            boundary,
            capture: plan.capture,
            refresh: plan.refresh,
            measure_pinned: plan.measure_pinned,
            filter: programs,
            lookup: (programs && source && !pinned && !scoped).then_some(Lookup { names: !disabled }),
            question: (programs && ask).then_some(crate::agent_mode::control_names::REQUEST_USER_INPUT),
        }
    }
}
