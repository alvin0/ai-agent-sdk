//! Managed-team coordination facts: notice attribution, the projection a step
//! decision was bound to, and the lead-only peer-wait guard.

use super::{Js, JsResult};

const MANAGED_PRODUCERS: [&str; 2] = ["managed-team", "managed-team-settlement"];
const QUEUED_WAIT: &str = "cannot peer-wait on a queued worker; return work to the lead";

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let input = js.elements(&js.get_static(args, "1")?)?;
    let at = |index: usize| input.get(index).cloned().unwrap_or_else(|| js.undefined());
    let hooks = js.get_static(args, "2")?;
    match operation.as_str() {
        "noticeRequest" => {
            js.call(&store(js, &hooks, "notices")?, "set", &[at(0), at(1)])?;
            Ok(at(0))
        }
        "noticeProducer" => js.call(&store(js, &hooks, "notices")?, "get", &[at(0)]),
        "isNotice" => Ok(js.boolean(is_notice(js, &at(0))?)),
        "bindSources" => bind_sources(js, &hooks, at(0), &at(1)),
        "sources" => js.call(&store(js, &hooks, "sources")?, "get", &[at(0)]),
        "guard" => guard(js, &hooks, [at(0), at(1), at(2), at(3)]),
        _ => Err(js.error("TypeError", "Unknown team notice operation")),
    }
}

/// A WeakMap kept on the hooks object, created on first use.
fn store<J: Js>(js: J, hooks: &J::Value, key: &'static str) -> JsResult<J> {
    let existing = js.get_static(hooks, key)?;
    if !js.is_undefined(&existing) {
        return Ok(existing);
    }
    let created = js.new_instance("WeakMap", &[])?;
    js.set_static(hooks, key, &created)?;
    Ok(created)
}

/// Coordination must be read by the lead without changing the user's task.
pub(super) fn is_notice<J: Js>(js: J, message: &J::Value) -> JsResult<J, bool> {
    if js.text(&js.get_static(message, "role")?).as_deref() != Some("user") {
        return Ok(false);
    }
    let source = js.get_static(message, "source")?;
    if js.text(&js.get_static(&source, "kind")?).as_deref() != Some("app") {
        return Ok(false);
    }
    let producer = js.text(&js.get_static(&source, "producer")?);
    Ok(producer.is_some_and(|producer| MANAGED_PRODUCERS.contains(&producer.as_str())))
}

/// A proceeding decision with its own messages gets a fresh identity bound
/// to the ids of the input it was projected from.
fn bind_sources<J: Js>(js: J, hooks: &J::Value, decision: J::Value, messages: &J::Value) -> JsResult<J> {
    let proceed = js.text(&js.get_static(&decision, "kind")?).as_deref() == Some("proceed");
    if !proceed || js.is_undefined(&js.get_static(&decision, "messages")?) {
        return Ok(decision);
    }
    let bound = js.object()?;
    js.spread(&bound, decision)?;
    let ids = js
        .elements(messages)?
        .iter()
        .map(|message| js.get_static(message, "id"))
        .collect::<Result<Vec<_>, _>>()?;
    let ids = js.new_instance("Set", &[js.array(&ids)?])?;
    js.call(&store(js, hooks, "sources")?, "set", &[bound.clone(), ids])?;
    Ok(bound)
}

/// Admit follow-ups through the harness, and forbid peers other than the
/// lead from waiting on a queued worker.
fn guard<J: Js>(js: J, hooks: &J::Value, [team, lead, admit, queued]: [J::Value; 4]) -> JsResult<J> {
    let internals = js.call(hooks, "teamInternals", &[team])?;
    let unguard_wake = js.call(&internals, "guardWake", &[admit])?;
    let check = js.function(move |[sender, targets, _]| {
        if !js.equal(&sender, &lead) && js.truthy(&js.call(&targets, "some", std::slice::from_ref(&queued))?) {
            return Err(js.error("Error", QUEUED_WAIT));
        }
        Ok(js.undefined())
    })?;
    let unguard_wait = js.call(&internals, "guardWait", &[check])?;
    js.function(move |_| {
        js.invoke(&unguard_wake, &js.undefined(), &[])?;
        js.invoke(&unguard_wait, &js.undefined(), &[])?;
        Ok(js.undefined())
    })
}
