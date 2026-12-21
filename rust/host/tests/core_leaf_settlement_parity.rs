use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError},
        leaf::settlement,
    },
};
use serde_json::Value;

#[tokio::test(flavor = "current_thread")]
async fn settlement_race_matches_typescript_recording() -> Result<(), Box<dyn std::error::Error>> {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../../../tests/fixtures/parity/async/settlement.json"))?;
    for row in rows {
        let delay = row.get("delay").and_then(Value::as_i64).ok_or("missing delay")?;
        if let Some(error) = row.get("error") {
            let actual = settlement::delay(f64::from(i32::try_from(delay)?))
                .err()
                .ok_or("expected invalid delay")?;
            assert_eq!(&serde_json::to_value(actual)?, error);
            continue;
        }
        let mode = row
            .get("promise")
            .and_then(Value::as_str)
            .ok_or("missing settlement mode")?
            .to_owned();
        let host = TokioHost::new()?.with_callback("close", async move |_, _| match mode.as_str() {
            "fulfilled" => Ok(Value::Null),
            "rejected" => Err(HostError::Callback(Value::Null)),
            _ => std::future::pending().await,
        });
        let signal = AbortController::new().signal();
        let actual = settlement::wait(&host, &signal, u64::try_from(delay)?).await?;
        assert_eq!(Some(actual), row.get("result").and_then(Value::as_bool));
    }
    Ok(())
}
