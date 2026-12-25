//! Release every live lease even after an earlier release failed. The host
//! observes an asynchronous around close before it starts model teardown.
use super::{Js, JsResult, Run};
use crate::js_glue::iterable;

impl<J: Js> Run<J> {
    pub(super) fn release_effects(&self) -> JsResult<J> {
        let j = self.js;
        let [host, leases, policy, reason, capture] =
            j.read_slots(&self.state, ["host", "leases", "policy", "closeReason", "capture"])?;
        let [timers, retire, programs, active] =
            j.read_slots(&leases, ["timers", "retireTimer", "programs", "inFlightTools"])?;
        let attempt = |result: JsResult<J>| {
            result.or_else(|error| {
                j.invoke(&capture, &j.undefined(), &[j.caught(error)?])?;
                Ok(j.undefined())
            })
        };
        attempt(j.call_static(&host, "release", &[]))?;
        if j.numeric(&j.get_static(&timers, "size")?) != Some(0.0) {
            iterable::for_each(j, &j.call_static(&timers, "keys", &[])?, |slot| {
                attempt(j.invoke(&retire, &j.undefined(), &[slot])).map(drop)
            })?;
        }
        let reason = attempt(j.invoke(&reason, &j.undefined(), &[]))?;
        if !j.nullish(&policy) {
            attempt(j.call_static(&policy, "close", std::slice::from_ref(&reason)))?;
        }
        if j.truthy(&programs) {
            let closes = j.get_static(&programs, "closes")?;
            iterable::for_each(j, &j.call_static(&closes, "values", &[])?, |close| {
                attempt(j.invoke(&close, &j.undefined(), std::slice::from_ref(&reason))).map(drop)
            })?;
            j.call_static(&j.get_static(&programs, "closes")?, "clear", &[])?;
            j.call_static(&j.get_static(&programs, "retained")?, "clear", &[])?;
        }
        attempt(j.call_static(&leases, "release", &[]))?;
        Ok(active)
    }
}
