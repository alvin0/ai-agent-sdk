//! Public evidence policies, validation of adapter replies and conformance checks.
mod loopback;
use ai_agent_sdk::{
    Agent, Error,
    decision::{
        Answer, BooleanGatePolicy, ChoiceGatePolicy, Decision, DecisionAdapter, EvidenceSource, Failure, Question,
        Report, evaluate_decision, gate_boolean, gate_choice, validate_decision_result,
    },
    runtime::http::{HttpModel, ModelProtocol},
    testkit::{ProviderConformanceCase, run_provider_conformance_suite},
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
type Test<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn recording() -> Test<Value> {
    Ok(serde_json::from_str(include_str!("decisions_and_checks.json"))?)
}

fn choice(source: &str) -> Test<Answer> {
    Ok(serde_json::from_value(
        json!({"type":"choice","choice":"ok","probabilities":{"ok":0.8,"review":0.2},
        "confidence":0.85,"probabilitySource":source}),
    )?)
}
fn boolean(p: f64) -> Test<Answer> {
    Ok(serde_json::from_value(json!({"type":"boolean","value":true,
        "probabilityTrue":p,"probabilitySource":"provider"}))?)
}

#[test]
fn gates_match_source_and_threshold_policies() -> Test {
    let policy = ChoiceGatePolicy::default()
        .margin(0.5)
        .probability(0.79)
        .confidence(0.85);
    let yes = BooleanGatePolicy::new(0.1, 0.95);
    let c = choice("provider")?;
    let missing = serde_json::from_value(json!({"type":"choice","choice":"ok"}))?;
    let bad = gate_boolean(&boolean(0.95)?, &BooleanGatePolicy::new(0.65, 0.3))
        .err()
        .ok_or("accepted bad limits")?;
    let allowed = policy.clone().sources([EvidenceSource::TokenLogprobs]);
    let cases = json!([
        gate_choice(&c, &policy)?,
        gate_choice(&c, &ChoiceGatePolicy::default().margin(0.7))?,
        gate_choice(&choice("model-generated")?, &policy)?,
        gate_choice(&choice("token-logprobs")?, &allowed)?,
        gate_choice(&missing, &policy)?,
        gate_boolean(&boolean(0.95)?, &yes)?,
        gate_boolean(&boolean(0.5)?, &yes)?,
        gate_boolean(&boolean(0.1)?, &yes)?,
        bad,
    ]);
    assert_eq!(recording()?.get("gates"), Some(&cases));
    Ok(())
}

struct Score(f64);
impl DecisionAdapter for Score {
    async fn decide(&self, input: &Decision) -> Result<Report, Failure> {
        assert_eq!(input.model, "fixture");
        reply(self.0).map_err(|_| Failure::transport("bad test data"))
    }
}
fn reply(score: f64) -> Result<Report, serde_json::Error> {
    let rating = serde_json::from_value(json!({"type":"score","score":score,
        "probabilities":{"0":0.2,"1":0.8},"probabilitySource":"provider"}))?;
    Ok(Report {
        model: "fixture".into(),
        answers: BTreeMap::from([("rating".into(), rating)]),
        usage: None,
        provider_request_id: None,
    })
}

#[tokio::test]
async fn validate_scores_before_returning_adapter_answers() -> Test {
    let mut request = Decision::new("fixture", "state");
    request.ask("rating", Question::score("Strength?", ["low", "high"]))?;
    let mut rows = vec![];
    for score in [0.8, 0.2, 1.1] {
        let direct = validate_decision_result(&request, reply(score)?);
        let via = evaluate_decision(&Score(score), &request).await;
        assert_eq!(json!(direct), json!(via));
        rows.push(match via {
            Ok(report) => json!(report),
            Err(error) => json!(error),
        });
    }
    assert_eq!(recording()?.get("scores"), Some(&json!(rows)));
    Ok(())
}

async fn candidate(server: tokio::net::TcpListener) -> std::io::Result<()> {
    for complete in [true, false] {
        let (mut socket, _) = server.accept().await?;
        let body = loopback::request(&mut socket, "/chat/completions").await?;
        assert_eq!(body.get("model"), Some(&json!("gpt-6-luna")));
        let mut data = String::from(concat!(
            r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":"hi"}}]}"#,
            "\n\n",
            r#"data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
            "\n\n"
        ));
        if complete {
            let usage = json!({"prompt_tokens":3,"completion_tokens":2,"total_tokens":5});
            data.push_str(&format!("data: {}\n\n", json!({"choices":[],"usage":usage})));
        }
        data.push_str("data: [DONE]\n\n");
        loopback::reply(socket, &data).await?;
    }
    Ok(())
}

async fn run(broken: bool) -> Test<Value> {
    let server = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/chat/completions", server.local_addr()?);
    let peer = (!broken).then(|| tokio::spawn(candidate(server)));
    let mut inputs = Vec::new();
    let report = run_provider_conformance_suite(|case| {
        inputs.push(json!(case));
        if broken {
            return Err(Error::host(case.private_sentinel));
        }
        let agent = Agent::builder("example").model(&case.route, "gpt-6-luna").build()?;
        let model = HttpModel::for_protocol(ModelProtocol::ChatCompletions, &url, || async { Ok("local".into()) })?;
        let session = agent.session().model_provider(case.route, model).open()?;
        Ok(ProviderConformanceCase::new(session).expected_total_tokens(5))
    })
    .await?;
    if let Some(peer) = peer {
        tokio::time::timeout(std::time::Duration::from_secs(3), peer).await???;
    }
    assert_eq!(report.failed, if broken { 3 } else { 0 });
    assert_eq!(report.passed, if broken { 0 } else { 3 });
    Ok(json!({"inputs":inputs,"checks":report.checks}))
}

#[tokio::test]
async fn stream_and_usage_checks_do_not_expose_fixture_failures() -> Test {
    let reference = recording()?;
    assert_eq!(reference.get("valid"), Some(&run(false).await?));
    assert_eq!(reference.get("failures"), Some(&run(true).await?));
    Ok(())
}
