use super::{Outcome, TextMode, fault, host_failure, input, invalid, malformed, string};
use crate::decision::get;
use crate::{
    execution::retry::RetryBackoff,
    io::{AbortController, AbortSignal, Host},
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    task::Poll,
};

pub(super) fn policy(op: &str, value: &Value, text: TextMode) -> Outcome {
    match op {
        "timeout" => {
            let name = string(get(value, "name"));
            if !input::bounded(get(value, "value"), 1.0, 2_147_483_647.0) {
                let message = format!("Invalid {name} timeout");
                return Err(if get(value, "plainError") == true {
                    json!({ "type": "Error", "message": message })
                } else {
                    invalid(message)
                });
            }
            Ok(get(value, "value").clone())
        }
        "batchLimits" => {
            if !input::bounded(get(value, "concurrency"), 1.0, 256.0) {
                return Err(invalid("Invalid decision batch concurrency"));
            }
            policy(
                "timeout",
                &json!({ "name": "decision batch", "value": get(value, "timeout") }),
                text,
            )?;
            if !input::bounded(get(value, "length"), 0.0, 1024.0) {
                return Err(invalid("Decision batch accepts at most 1024 inputs"));
            }
            Ok(Value::Null)
        }
        "preparedTarget" => {
            let label = string(get(value, "label"));
            if get(value, "provider") != get(value, "expectedProvider")
                || get(value, "model") != get(value, "expectedModel")
            {
                return Err(invalid(format!(
                    "Prepared {label}decision target does not match request"
                )));
            }
            if get(value, "differentRequest") == true {
                return Err(invalid(format!(
                    "Prepared {label}decision call cannot dispatch a different request"
                )));
            }
            Ok(Value::Null)
        }
        "routeLookup" => {
            let provider = get(value, "provider");
            if !get(value, "registered")
                .as_array()
                .is_some_and(|list| list.contains(provider))
            {
                return Err(fault(
                    "DECISION_ADAPTER_MISSING",
                    "No decision adapter registered for this route",
                ));
            }
            Ok(provider.clone())
        }
        "routes" => routes(value, text),
        _ => Err(invalid("Unknown decision policy")),
    }
}

fn routes(value: &Value, text: TextMode) -> Outcome {
    let routes = get(value, "routes").as_array().filter(|v| !v.is_empty()).filter(|v| {
        v.iter()
            .enumerate()
            .all(|(i, route)| !v.iter().take(i).any(|previous| previous == route))
    });
    let Some(routes) = routes else {
        return Err(json!({ "type": "Error", "message": get(value, "message") }));
    };
    for route in routes {
        input::identifier(route, "Provider route", false, text)?;
        if get(value, "registered")
            .as_array()
            .is_some_and(|list| list.contains(route))
        {
            return Err(fault("DECISION_ROUTE_CONFLICT", "Decision route already registered"));
        }
    }
    Ok(Value::Null)
}

pub(super) async fn deadline<F: Future<Output = Outcome>>(
    host: &impl Host,
    parent: &AbortSignal,
    (timeout, message): (Option<u64>, &str),
    work: impl FnOnce(AbortSignal) -> F,
) -> Outcome {
    let controller = AbortController::child(parent);
    let signal = controller.signal();
    let mut work = std::pin::pin!(work(signal));
    let mut timer = std::pin::pin!(async {
        if let Some(ms) = timeout {
            let _ = controller.timeout_after(host, ms, fault("TIMEOUT", message)).await;
        }
    });
    let mut timer_done = false;
    poll_fn(|cx| {
        if !timer_done {
            timer_done = timer.as_mut().poll(cx).is_ready();
        }
        work.as_mut().poll(cx)
    })
    .await
}

pub(super) async fn prepare(host: &impl Host, _: &Value, signal: &AbortSignal) -> Outcome {
    host.call("prepare", Value::Null, signal).await.map_err(host_failure)
}

pub(super) async fn evaluate(host: &impl Host, plan: &Value, parent: &AbortSignal, text: TextMode) -> Outcome {
    let timeout = get(plan, "timeoutMs").as_u64();
    let message = if get(plan, "llm") == true {
        "LLM decision deadline exceeded"
    } else {
        "Decision deadline exceeded"
    };
    deadline(host, parent, (timeout, message), |signal| async move {
        let info = prepare(host, plan, &signal).await?;
        if get(plan, "llm") != true {
            input::metadata(&info, text)?;
        }
        if get(&info, "provider") != get(plan, "provider") || get(&info, "id") != get(plan, "model") {
            let error = if get(plan, "llm") == true {
                "Prepared LLM decision identity mismatch"
            } else {
                "Prepared decision model identity mismatch"
            };
            return Err(malformed(error));
        }
        call_retry(host, get(plan, "policy"), &info, &signal).await
    })
    .await
}

async fn call_retry(host: &impl Host, policy: &Value, info: &Value, signal: &AbortSignal) -> Outcome {
    let max_delay = get(policy, "maxDelayMs").as_f64().unwrap_or_default();
    let backoff = RetryBackoff {
        initial_delay: get(policy, "initialDelayMs").as_f64().unwrap_or_default(),
        max_delay,
        jitter_ratio: get(policy, "jitterRatio").as_f64().unwrap_or_default(),
    };
    let mut retries = 0_u32;
    loop {
        let failure = match host.call("evaluate", info.clone(), signal).await {
            Ok(value) => return Ok(value),
            Err(error) => host_failure(error),
        };
        if let Some(abort) = signal.reason() {
            return Err(abort);
        }
        let details = get(&failure, "providerFailure");
        let code = get(details, "code");
        let retry = get(policy, "mode") == "always"
            || (u64::from(retries) < get(policy, "maxRetries").as_u64().unwrap_or_default()
                && get(policy, "retryableCodes")
                    .as_array()
                    .is_some_and(|list| list.contains(code)));
        if !retry || code == "ABORTED" {
            return Err(failure);
        }
        retries = retries.saturating_add(1);
        let delay = if let Some(delay) = get(details, "providerRetryAfterMs").as_f64() {
            delay.min(max_delay)
        } else {
            let sample = host.call("random", Value::Null, signal).await.map_err(host_failure)?;
            backoff
                .delay(f64::from(retries), sample.as_f64().unwrap_or_default())
                .unwrap_or_default()
        };
        host.call(
            "retry",
            json!({ "nextAttemptNumber": retries.saturating_add(1),
            "delayMs": delay, "failureCode": code }),
            signal,
        )
        .await
        .map_err(host_failure)?;
        host.sleep(timer_ms(delay), signal).await.map_err(host_failure)?;
    }
}

fn timer_ms(ms: f64) -> u64 {
    if !(1.0..=2_147_483_647.0).contains(&ms) {
        return 1;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "bounded positive JS timer delay"
    )]
    let result = ms as u64;
    result
}

pub(super) async fn batch(host: &impl Host, plan: &Value, parent: &AbortSignal) -> Outcome {
    deadline(
        host,
        parent,
        (get(plan, "timeoutMs").as_u64(), "Decision batch deadline exceeded"),
        |signal| async move { batch_items(host, plan, &signal).await },
    )
    .await
}

async fn batch_items(host: &impl Host, plan: &Value, signal: &AbortSignal) -> Outcome {
    let items = get(plan, "items").as_array().map_or(&[][..], Vec::as_slice);
    let concurrency = get(plan, "concurrency")
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(4);
    let next = Cell::new(0);
    let results = RefCell::new(vec![Value::Null; items.len()]);
    let worker = || async {
        while !signal.is_aborted() {
            let i = next.get();
            let Some(item) = items.get(i) else {
                break;
            };
            next.set(i + 1);
            let result = deadline(
                host,
                signal,
                (item.as_u64(), "Decision item deadline exceeded"),
                |item_signal| async move { host.call("item", json!(i), &item_signal).await.map_err(host_failure) },
            )
            .await;
            if let Some(slot) = results.borrow_mut().get_mut(i) {
                *slot = match result {
                    Ok(value) => json!({ "status": "fulfilled", "value": value }),
                    Err(reason) => json!({ "status": "rejected", "reason": reason }),
                };
            }
        }
    };
    let mut workers: Vec<_> = (0..concurrency.min(items.len()))
        .map(|_| Some(Box::pin(worker())))
        .collect();
    poll_fn(|cx| {
        for worker in &mut workers {
            if worker.as_mut().is_some_and(|work| work.as_mut().poll(cx).is_ready()) {
                *worker = None;
            }
        }
        if workers.iter().all(Option::is_none) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
    drop(workers);
    signal.reason().map_or_else(|| Ok(json!(results.into_inner())), Err)
}
