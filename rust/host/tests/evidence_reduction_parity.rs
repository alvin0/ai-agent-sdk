use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortSignal, HostError, bridge::policy::Fault},
        tool_output::reduction,
    },
};
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn verify(input: &Value, proposal: &Value) -> Result<Value, Fault> {
    let lines = field(proposal, "lines");
    reduction::dispatch("evidenceVerify", input, &mut |kind, value| {
        Ok(match kind {
            "count" if &value == field(proposal, "status") => json!(lines.as_array().map(Vec::len)),
            "claim" => {
                let row = value
                    .as_u64()
                    .and_then(|val| usize::try_from(val).ok())
                    .and_then(|index| lines.get(index))
                    .unwrap_or_default();
                json!([field(row, "line"), field(row, "text")])
            }
            _ => Value::Null,
        })
    })
}

#[tokio::test(flavor = "current_thread")]
async fn matches_typescript_reductions_and_generation_requests() -> TestResult {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/tool/evidence-reduction.json"
    ))?;
    let signal = AbortSignal::default();
    for row in field(&fixture, "rows").as_array().ok_or("rows")? {
        let input = field(row, "input");
        let proposal = field(row, "proposal");
        let diagnostic = reduction::dispatch("evidenceLines", field(input, "text"), &mut |_, _| Ok(Value::Null))?;
        assert_eq!(&diagnostic, field(row, "required"));
        let recorded = field(row, "request").clone();
        let response = proposal.to_string();
        let authority = input.clone();
        let candidate = proposal.clone();
        let host = TokioHost::new()?
            .with_callback("reduce", async move |_, _| {
                verify(&authority, &candidate).map_err(host_error)
            })
            .with_callback("generate", async move |request, _| {
                assert_eq!(request, recorded);
                Ok(json!(response))
            })
            .with_callback("parse", async |output, _| {
                let text = output.as_str().unwrap_or_default();
                Ok(json!(serde_json::from_str::<Value>(text).is_ok()))
            });
        let outcome = reduction::run("toolEvidenceReduce", input, &host, &signal)
            .await
            .map_err(|error| error.to_string())?;
        assert_eq!(&outcome, field(row, "outcome"));
        let mut request = input.clone();
        request
            .as_object_mut()
            .ok_or("input")?
            .insert("limits".to_owned(), json!([262144, 65536]));
        reduction::run("toolEvidenceModel", &request, &host, &signal)
            .await
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn host_error(fault: Fault) -> HostError {
    HostError::Callback(json!({"name": fault.name, "message": fault.message}))
}
