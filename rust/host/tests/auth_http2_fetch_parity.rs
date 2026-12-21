use ai_agent_sdk::{
    TokioHost,
    core::{
        io::{AbortController, HostError},
        node,
    },
};
use serde_json::{Value, json};
use std::{cell::RefCell, error::Error, future::ready, rc::Rc};

#[tokio::test]
async fn http2_cross_origin_redirect_matches_the_typescript_fallback() -> Result<(), Box<dyn Error>> {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/auth-node/http2-fetch.json"
    ))?;
    let request = fixture.get("request").ok_or("missing request")?;
    let redirect = fixture.get("redirect").ok_or("missing redirect")?;
    let state = Rc::new(RefCell::new(json!({
        "url": "https://loopback.invalid/redirect", "method": request.get("method"),
        "headers": request.get("headers"), "hasBody": true,
    })));
    let response = json!({
        "status": redirect.get("status"), "location": redirect.get("location"),
        "method": request.get("method"), "redirect": "follow", "stream": false,
    });
    let host = request_callbacks(TokioHost::new()?, &state, response);
    let captured = Rc::new(RefCell::new(Vec::new()));
    let host = host.with_callback("node.http2.fallback", {
        let captured = Rc::clone(&captured);
        move |prepared, _| {
            assert_eq!(prepared, true);
            captured.borrow_mut().push(state.borrow().clone());
            ready(Err(HostError::Callback(json!({ "handle": 1 }))))
        }
    });
    let result = node::run(
        &host,
        "auth.http2.fetch",
        json!({ "closed": false }),
        &AbortController::new().signal(),
    )
    .await;
    assert_eq!(
        result.err().and_then(|error| error.get("handle").cloned()),
        Some(json!(1))
    );
    assert_eq!(fixture.pointer("/fallback/captured"), Some(&json!(*captured.borrow())));
    Ok(())
}

fn request_callbacks(host: TokioHost, state: &Rc<RefCell<Value>>, response: Value) -> TokioHost {
    let mut host = host.with_callback("node.http2.url", {
        let state = Rc::clone(state);
        move |_, _| {
            let url = state.borrow();
            let protocol = url
                .get("url")
                .and_then(Value::as_str)
                .and_then(|url| url.split_once(':'));
            ready(Ok(
                json!({ "protocol": protocol.map(|(scheme, _)| format!("{scheme}:")) }),
            ))
        }
    });
    for effect in ["node.http2.prepare", "node.http2.acquire", "node.http2.cancel"] {
        host = host.with_callback(effect, |_, _| ready(Ok(Value::Null)));
    }
    host = host.with_callback("node.http2.exchange", move |_, _| ready(Ok(response.clone())));
    let location = Rc::new(RefCell::new(Value::Null));
    host = host.with_callback("node.http2.next", {
        let location = Rc::clone(&location);
        move |value, _| {
            location.replace(value);
            ready(Ok(json!(true)))
        }
    });
    host = host.with_callback("node.http2.redirect", {
        let state = Rc::clone(state);
        move |plan, _| {
            apply_redirect(&mut state.borrow_mut(), location.borrow().clone(), &plan);
            ready(Ok(Value::Null))
        }
    });
    host
}

fn apply_redirect(request: &mut Value, location: Value, plan: &Value) {
    let Some(request) = request.as_object_mut() else { return };
    request.insert("url".into(), location);
    if plan.get("toGet") == Some(&Value::Bool(true)) {
        request.insert("method".into(), json!("GET"));
        request.insert("hasBody".into(), json!(false));
    }
    let Some(headers) = request.get_mut("headers").and_then(Value::as_object_mut) else {
        return;
    };
    for name in plan
        .get("remove")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        headers.remove(name);
    }
}
