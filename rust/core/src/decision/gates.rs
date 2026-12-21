use super::{
    Outcome, invalid,
    result::{probability, source},
};
use crate::decision::get;
use serde_json::{Value, json};

fn abstain(reason: &str) -> Outcome {
    Ok(json!({ "status": "abstained", "reason": reason }))
}

pub(super) fn gate(op: &str, answer: &Value, policy: &Value) -> Outcome {
    let choice = op == "choiceGate";
    let thresholds = ["minConfidence", "minProbability", "minMargin"].map(|key| policy.get(key));
    let min = probability(get(policy, "falseMax"));
    let max = probability(get(policy, "trueMin"));
    if choice {
        if thresholds.iter().all(Option::is_none) || thresholds.iter().flatten().any(|v| probability(v).is_none()) {
            return Err(invalid("Choice gate requires valid explicit thresholds"));
        }
    } else if !min.zip(max).is_some_and(|(min, max)| min < max) {
        return Err(invalid("Boolean gate requires falseMax < trueMin within [0, 1]"));
    }
    let default = json!(["provider"]);
    let allowed = policy
        .get("allowedSources")
        .filter(|v| !v.is_null())
        .unwrap_or(&default);
    let allowed = allowed
        .as_array()
        .filter(|list| list.iter().all(source))
        .ok_or_else(|| invalid("Invalid decision evidence sources"))?;
    let Some(provenance) = answer.get("probabilitySource") else {
        return abstain("missing-evidence");
    };
    if !allowed.contains(provenance) {
        return abstain("untrusted-evidence");
    }
    if choice {
        return choice_gate(answer, thresholds.map(|v| v.and_then(probability)));
    }
    let Some(p) = probability(get(answer, "probabilityTrue")) else {
        return abstain("missing-evidence");
    };
    match (min, max) {
        (Some(min), _) if p <= min => Ok(json!({ "status": "accepted", "value": false })),
        (_, Some(max)) if p >= max => Ok(json!({ "status": "accepted", "value": true })),
        _ => abstain("below-threshold"),
    }
}

fn choice_gate(answer: &Value, [confidence, minimum, margin]: [Option<f64>; 3]) -> Outcome {
    if let Some(min) = confidence {
        let Some(p) = probability(get(answer, "confidence")) else {
            return abstain("missing-evidence");
        };
        if p < min {
            return abstain("below-threshold");
        }
    }
    if minimum.is_some() || margin.is_some() {
        let choice = super::string(get(answer, "choice"));
        let probabilities = get(answer, "probabilities");
        let Some(selected) = probabilities.get(choice).and_then(probability) else {
            return abstain("missing-evidence");
        };
        if minimum.is_some_and(|min| selected < min) {
            return abstain("below-threshold");
        }
        if let Some(margin) = margin {
            let Some(max) = maximum_competitor(probabilities, choice) else {
                return abstain("missing-evidence");
            };
            if selected - max < margin {
                return abstain("below-threshold");
            }
        }
    }
    Ok(json!({ "status": "accepted", "value": get(answer, "choice") }))
}

fn maximum_competitor(probabilities: &Value, choice: &str) -> Option<f64> {
    let competitors = probabilities
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| key.as_str() != choice)
        .map(|(_, v)| probability(v));
    let mut max: Option<f64> = None;
    for competitor in competitors {
        let p = competitor?;
        max = Some(max.map_or(p, |max| max.max(p)));
    }
    max
}
