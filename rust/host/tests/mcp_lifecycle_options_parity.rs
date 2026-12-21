#![cfg(feature = "companion-mcp")]

use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError},
        mcp::{dispatch, finish_oauth},
    },
};
use serde_json::Value;
use std::{cell::RefCell, io, rc::Rc};

#[test]
fn replays_typescript_lifecycle_options() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/mcp/lifecycle-options.json"
    ))?;
    for case in cases {
        let operation = case
            .get("operation")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("missing operation"))?;
        let input = case
            .get("input")
            .cloned()
            .ok_or_else(|| io::Error::other("missing input"))?;
        let expected = case
            .get("expected")
            .ok_or_else(|| io::Error::other("missing expected outcome"))?;
        match dispatch(operation, input) {
            Ok(value) => assert_eq!(Some(&value), expected.get("ok"), "{case}"),
            Err(error) => assert_eq!(Some(&error), expected.get("error"), "{case}"),
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn replays_typescript_oauth_callback_completion() -> Result<(), Box<dyn std::error::Error>> {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/parity/mcp/oauth-completion.json"))?;
    for case in cases {
        let visited = Rc::new(RefCell::new(Vec::new()));
        let host = oauth_host(&case, &visited)?;
        let actual = finish_oauth(&host, &AbortController::new().signal())
            .await
            .unwrap_or_else(|error| error);
        assert_eq!(Some(&actual), case.get("error"));
        assert_eq!(Some(&serde_json::json!(*visited.borrow())), case.get("trace"));
    }
    Ok(())
}

fn oauth_host(case: &Value, visited: &Rc<RefCell<Vec<&'static str>>>) -> Result<TokioHost, HostError> {
    let mut host = TokioHost::new()?;
    for name in ["exchangeAuthorization", "closeAuthorization", "reconnectAuthorized"] {
        let visited = Rc::clone(visited);
        let error = case.get("error").filter(|value| value.is_string()).cloned();
        host = host.with_callback(name, async move |_, _| {
            visited.borrow_mut().push(name);
            if name == "exchangeAuthorization"
                && let Some(error) = &error
            {
                return Err(HostError::Callback(error.clone()));
            }
            Ok(Value::Null)
        });
    }
    Ok(host)
}
