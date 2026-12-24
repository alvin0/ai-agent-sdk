use super::{Answer, Authorization, Before, BrokerAnswer, Effect, Fault, Permission, PolicyId, Source};
use crate::run_engine::tool_batch::HostValueId;

fn args(id: u32) -> Result<HostValueId, Fault> {
    serde_json::from_value(serde_json::json!(id)).map_err(|_| Fault::UnexpectedCompletion)
}

fn permission(decision: Answer, updated_args: Option<HostValueId>) -> Permission {
    Permission {
        decision,
        updated_args,
        reason: None,
        by: None,
        deferred: false,
    }
}

fn request_with_prior_approval(original: HostValueId) -> Result<Authorization, Fault> {
    let mut call = Authorization::new("lookup".into(), original, vec![PolicyId(0), PolicyId(1)], (true, true));
    assert!(matches!(call.start()?, Effect::Before { revision: false, .. }));
    assert!(matches!(
        call.before(Before::Ask {
            reason: None,
            kept: false
        })?,
        Effect::Permission {
            policy: PolicyId(0),
            ..
        }
    ));
    assert!(matches!(
        call.permission(permission(Answer::Allow, None))?,
        Effect::Permission {
            policy: PolicyId(1),
            ..
        }
    ));
    Ok(call)
}

#[test]
fn revisions_revoke_an_earlier_approval_and_are_reviewed_before_broker() -> Result<(), Fault> {
    let mut call = request_with_prior_approval(args(1)?)?;
    let candidate = args(2)?;
    assert!(matches!(
        call.permission(permission(Answer::Abstain, Some(candidate)))?,
        Effect::Before {
            revision: true,
            args: revised
        } if revised == candidate
    ));
    assert!(matches!(
        call.before(Before::Allow)?,
        Effect::Broker { args: revised, .. } if revised == candidate
    ));
    assert!(matches!(
        call.broker(BrokerAnswer::Deny, None)?,
        Effect::NotifyDenied {
            by: Source::Approver,
            ..
        }
    ));
    assert!(matches!(call.notified()?, Effect::Declined { .. }));
    assert!(matches!(call.notified(), Err(Fault::UnexpectedCompletion)));
    Ok(())
}

#[test]
fn a_reason_that_the_host_keeps_is_asked_again_for_the_refusal() -> Result<(), Fault> {
    let kept = || Before::Ask {
        reason: None,
        kept: true,
    };
    let mut call = Authorization::new("lookup".into(), args(1)?, Vec::new(), (false, false));
    call.start()?;
    assert!(matches!(call.before(kept())?, Effect::Reason));
    assert!(matches!(
        call.explained(Some("restricted".into()))?,
        Effect::Declined { reason } if reason == "restricted"
    ));
    let mut call = Authorization::new("lookup".into(), args(1)?, Vec::new(), (true, false));
    call.start()?;
    assert!(matches!(call.before(kept())?, Effect::Broker { reason: None, .. }));
    assert!(matches!(call.explained(None), Err(Fault::UnexpectedCompletion)));
    assert!(matches!(
        call.broker(BrokerAnswer::Deny, Some("last".into()))?,
        Effect::Declined { reason } if reason == "last"
    ));
    Ok(())
}
