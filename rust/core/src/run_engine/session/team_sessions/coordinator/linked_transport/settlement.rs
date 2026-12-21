//! Publish the terminal event and settlement for a single send lease.
//! The next ready delivery cannot outlive the coordinator.
use super::{Finished, ManagedFault, Record, Send, Wake, encode};
use serde::Serialize;

#[derive(Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Settlement {
    Accept,
    RejectResult,
    RejectCause,
}

fn completion(accepted: bool, returned: bool) -> Settlement {
    match (accepted, returned) {
        (true, _) => Settlement::Accept,
        (false, true) => Settlement::RejectResult,
        (false, false) => Settlement::RejectCause,
    }
}

pub(super) fn finish(
    (started, returned): (bool, bool),
    (accepted, error): (Option<&Record>, Option<String>),
    closing: bool,
    (wake, ready): (Option<Wake>, Option<Send<'_>>),
) -> Result<String, ManagedFault> {
    let event = started.then_some(if accepted.is_some() {
        "member-run-end"
    } else {
        "member-run-error"
    });
    Ok(encode(&Finished {
        completion: completion(accepted.is_some(), returned),
        event,
        accepted,
        error,
        wake: wake.filter(|_| !closing),
        ready: ready.filter(|_| !closing),
    })?)
}

#[cfg(test)]
mod tests {
    use super::{Settlement::*, completion, finish};
    use serde_json::json;
    #[test]
    fn preserve_order_and_the_original_exception() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(completion(false, false), RejectCause);
        assert_eq!(completion(true, false), Accept);
        assert_eq!(completion(true, true), Accept);
        assert_eq!(completion(false, true), RejectResult);
        for (started, returned, closing) in [(false, false, false), (true, false, false), (true, true, true)] {
            let wire = finish((started, returned), (None, None), closing, (None, None))?;
            let receipt: serde_json::Value = serde_json::from_str(&wire)?;
            assert_eq!(
                receipt.get("event"),
                Some(&json!(started.then_some("member-run-error")))
            );
            assert_eq!(receipt.get("completion"), Some(&json!(completion(false, returned))));
        }
        Ok(())
    }
}
