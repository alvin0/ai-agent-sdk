//! The host-reported status and required excerpts remain authoritative.
use ai_agent_sdk::{
    Cancel, Error, EvidenceInput, EvidenceLine, EvidenceModelLimits, EvidenceReducer, EvidenceRequest, EvidenceStatus,
    ProposedEvidence, diagnostic_line_numbers, reduce_evidence,
};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

type Test = Result<(), Box<dyn std::error::Error>>;

fn input() -> EvidenceInput {
    EvidenceInput {
        text: format!(
            "ready\n{}FAIL! spec.ts:9\nmissing path\nexit 1",
            "compile work 🌏\n".repeat(40)
        ),
        status: EvidenceStatus::Fail,
        required_lines: vec![1],
        cancel: Cancel::new(),
    }
}

fn proposal(ids: &[u32]) -> Result<ProposedEvidence, Error> {
    let source = input();
    let lines = ids
        .iter()
        .copied()
        .map(|line| {
            let offset = usize::try_from(line.saturating_sub(1)).map_err(|_| Error::host("line"))?;
            let text = source
                .text
                .split('\n')
                .nth(offset)
                .ok_or_else(|| Error::host("line"))?
                .into();
            Ok(EvidenceLine { line, text })
        })
        .collect::<Result<_, Error>>()?;
    Ok(ProposedEvidence {
        status: EvidenceStatus::Fail,
        lines,
    })
}

fn select() -> Result<Vec<u32>, Error> {
    let mut ids = vec![1, 2];
    ids.extend(diagnostic_line_numbers(&input().text)?);
    Ok(ids)
}

async fn check_limits(before: u32, after: u32) -> Result<Value, Error> {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let saved = requests.clone();
    let limits = EvidenceModelLimits {
        max_input_bytes: before,
        max_output_bytes: after,
    };
    let model = EvidenceReducer::model(limits, move |request: EvidenceRequest| {
        let saved = saved.clone();
        async move {
            saved.lock().map_err(|_| Error::host("requests"))?.push(json!([
                request.system,
                request.prompt,
                request.cancel.reason().is_none()
            ]));
            Ok(json!(proposal(&select()?)?).to_string())
        }
    })?;
    let result = model.reduce(input()).await;
    let requests = requests.lock().map_err(|_| Error::host("requests"))?;
    Ok(match result {
        Ok(result) => json!({"requests":*requests,"result":result}),
        Err(Error::Limit { message, .. }) => json!({"requests":*requests,"error":message}),
        Err(error) => return Err(error),
    })
}

#[tokio::test]
async fn evidence_protocol_and_request_limits_match_the_reference() -> Test {
    let cases: Value = serde_json::from_str(include_str!("evidence.json"))?;
    let data = input();
    let diagnostics = [
        data.text.as_str(),
        "ok\nclean\n",
        "one\npassed 4\na\nb\nc\nd\n",
        "a\nb\nFatalError\nc\n\nd",
    ]
    .map(diagnostic_line_numbers)
    .into_iter()
    .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(cases.get("diagnostics"), Some(&json!(diagnostics)));
    let mut models = vec![];
    for (before, after) in [(10, 10), (780, 1000), (2000, 10), (2000, 1000)] {
        models.push(check_limits(before, after).await?);
    }
    assert_eq!(cases.get("models"), Some(&json!(models)));
    Ok(())
}

async fn reduce(proposal: Option<ProposedEvidence>, required: &[u32]) -> Value {
    let reducer = EvidenceReducer::new(move |_| {
        let candidate = proposal.clone();
        async move { candidate.ok_or_else(|| Error::host("gone")) }
    });
    let result = reduce_evidence(input(), &reducer, required).await;
    let body = if result.text == input().text {
        "original"
    } else {
        &result.text
    };
    json!({"accepted":result.accepted,"reason":result.reason,"text":body})
}

#[tokio::test]
async fn an_unverified_reduction_returns_the_original_log() -> Test {
    let cases: Value = serde_json::from_str(include_str!("evidence.json"))?;
    let ids = select()?;
    let mut wrong = proposal(&ids)?;
    wrong.status = EvidenceStatus::Pass;
    let mut duplicate = ids.clone();
    duplicate.push(1);
    let mut bad = proposal(&[1])?;
    bad.lines.first_mut().ok_or("line")?.text = "changed".into();
    let all = u32::try_from(input().text.lines().count())?;
    let values = [
        proposal(&ids)?,
        wrong,
        proposal(&[1, 2])?,
        proposal(&duplicate)?,
        bad,
        proposal(ids.get(1..).ok_or("tail")?)?,
        proposal(&(1..=all).collect::<Vec<_>>())?,
    ];
    let mut reductions = vec![];
    for candidate in values {
        reductions.push(reduce(Some(candidate), &[2]).await)
    }
    reductions.push(reduce(None, &[]).await);
    reductions.push(reduce(None, &[0]).await);
    assert_eq!(cases.get("reductions"), Some(&json!(reductions)));
    Ok(())
}

#[tokio::test]
async fn verifier_distinguishes_invalid_lines_from_failure_and_cancellation() -> Test {
    let cases: Value = serde_json::from_str(include_str!("evidence.json"))?;
    let mut rejections = Vec::new();
    for text in [
        "{",
        "{}",
        r#"{"status":"fail","lines":0}"#,
        r#"{"status":"fail","lines":[{"line":0}]}"#,
        r#"{"status":"fail","lines":[null]}"#,
        r#"{"status":"pass","lines":[null]}"#,
        r#"{"status":"fail","lines":[{},null]}"#,
    ] {
        let reducer = EvidenceReducer::model(Default::default(), move |_| async move { Ok(text.to_owned()) })?;
        let result = reduce_evidence(input(), &reducer, &[]).await;
        assert_eq!(result.text, input().text);
        rejections.push(json!(result.reason));
    }
    let body = json!(proposal(&select()?)?)
        .to_string()
        .replace(r#""line":1,"#, r#""line":1.0,"#);
    let reducer = EvidenceReducer::model(Default::default(), move |_| {
        let body = body.clone();
        async move { Ok(body) }
    })?;
    rejections.push(json!(reduce_evidence(input(), &reducer, &[]).await.reason));
    for before in [true, false] {
        rejections.push(cancelled_reduction(before).await?);
    }
    assert_eq!(cases.get("rejections"), Some(&json!(rejections)));
    Ok(())
}

async fn cancelled_reduction(before: bool) -> Result<Value, Box<dyn std::error::Error>> {
    let request = input();
    let caller = request.cancel.clone();
    if before {
        caller.cancel("done");
    }
    let trace = Arc::new(Mutex::new(Vec::new()));
    let calls = trace.clone();
    let reducer = EvidenceReducer::new(move |request| {
        let trace = trace.clone();
        let signal = caller.clone();
        async move {
            signal.cancel("done");
            let cancelled = request.cancel.reason().is_some();
            trace.lock().map_err(|_| Error::host("mutex"))?.push(cancelled);
            proposal(&select()?)
        }
    });
    let result = reduce_evidence(request, &reducer, &[]).await;
    let calls = calls.lock().map_err(|_| "mutex")?;
    Ok(json!([*calls, result.reason, result.text == input().text]))
}
