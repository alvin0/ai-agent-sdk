//! Validate optimizer policy before acquiring any resources.
use ai_agent_sdk::{ContextMilestone, ContextOptimizerOptions, Error};
use serde_json::{Value, json};

type Test = Result<(), Box<dyn std::error::Error>>;
type Options = ContextOptimizerOptions;

fn outcome(result: Result<(), Error>) -> Value {
    match result {
        Ok(()) => Value::Null,
        Err(Error::Config { message }) => Value::String(message),
        Err(other) => json!(["unexpected", other.to_string()]),
    }
}

#[test]
fn defaults_and_minimum_thresholds_match_the_reference() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("optimizer_bounds.json"))?;
    let base = Options::default();
    let options = [
        base,
        Options {
            summary_bytes: 256,
            ..base
        },
        Options {
            summary_bytes: 255,
            ..base
        },
        Options {
            observation_threshold_bytes: 0,
            ..base
        },
        Options {
            full_requests: 0,
            ..base
        },
        Options {
            max_observations: 0,
            ..base
        },
        Options {
            max_milestones: 0,
            ..base
        },
        Options {
            reduction_threshold_bytes: 0,
            ..base
        },
    ];
    assert_eq!(
        fixture.get("options"),
        Some(&json!(options.map(|o| outcome(o.validate()))))
    );
    Ok(())
}

#[test]
fn milestone_costs_and_utf8_boundaries_match_the_reference() -> Test {
    let fixture: Value = serde_json::from_str(include_str!("optimizer_bounds.json"))?;
    let proposals = milestone_inputs();
    let outcomes = proposals
        .into_iter()
        .map(|proposal| outcome(proposal.validate()))
        .collect::<Vec<_>>();
    assert_eq!(fixture.get("milestones"), Some(&json!(outcomes)));
    Ok(())
}

fn milestone_inputs() -> Vec<ContextMilestone> {
    let base = ContextMilestone {
        id: "a".into(),
        summary: "fine".into(),
        through_seq: 1,
        remaining_turns: 1,
        compaction_cost: 0.0,
        history_token_cost: None,
    };
    let mut proposals = vec![
        base.clone(),
        ContextMilestone {
            id: "🌏".repeat(32),
            ..base.clone()
        },
        ContextMilestone {
            summary: "🌏".repeat(2048),
            ..base.clone()
        },
        ContextMilestone {
            id: "🌏".repeat(33),
            ..base.clone()
        },
        ContextMilestone {
            summary: "🌏".repeat(2049),
            ..base.clone()
        },
        ContextMilestone {
            id: "\u{feff}".into(),
            ..base.clone()
        },
        ContextMilestone {
            summary: String::new(),
            ..base.clone()
        },
    ];
    proposals.extend(costs(base));
    proposals
}
fn costs(base: ContextMilestone) -> [ContextMilestone; 6] {
    [
        ContextMilestone {
            remaining_turns: 0,
            ..base.clone()
        },
        ContextMilestone {
            through_seq: 0,
            ..base.clone()
        },
        ContextMilestone {
            compaction_cost: f64::NAN,
            ..base.clone()
        },
        ContextMilestone {
            history_token_cost: Some(f64::INFINITY),
            ..base.clone()
        },
        ContextMilestone {
            history_token_cost: Some(0.0),
            ..base.clone()
        },
        ContextMilestone {
            compaction_cost: 0.5,
            history_token_cost: Some(0.01),
            ..base
        },
    ]
}
