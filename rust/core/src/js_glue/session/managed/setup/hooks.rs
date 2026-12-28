//! Lifecycle hook layers, and the guards a worker shares with its lead.
use super::{Js, JsResult, encode, from_ref, worker_policy};
use crate::js_glue::{Type, host_helpers::type_name, iterable};

/// One hook source, a list of sources, or none, as a list.
fn sources<J: Js>(js: J, hooks: J::Value) -> JsResult<J> {
    if js.nullish(&hooks) {
        return js.array(&[]);
    }
    if js.is_array(&hooks)? {
        return Ok(hooks);
    }
    js.array(&[hooks])
}

/// Join the common and the member hooks in the order the team plan gives.
pub(in crate::js_glue::session::managed) fn member_hooks<J: Js>(
    js: J,
    order: &J::Value,
    [common, local]: [J::Value; 2],
) -> JsResult<J> {
    if js.equal(order, &js.null()) {
        return js.object();
    }
    let mut layers = Vec::new();
    for key in js.elements(order)? {
        let layer = if js.equal(&key, &js.string("common")) {
            &common
        } else {
            &local
        };
        layers.push(sources(js, layer.clone())?);
    }
    let hooks = js.call_static(&js.array(&layers)?, "flat", &[])?;
    js.record_static(&[("lifecycleHooks", hooks)])
}

/// Team coordination and observation wrap these methods before session capture.
pub(in crate::js_glue::session::managed) fn turn_hooks<J: Js>(js: J, options: J::Value, lead: bool) -> JsResult<J> {
    let hooks = js.get_static(&options, "hooks")?;
    if js.nullish(&hooks) {
        return Ok(options);
    }
    let copy = js.object()?;
    js.spread(&copy, hooks.clone())?;
    for key in ["checkpoint", "onTurnEnd", "beforeStep"] {
        if lead != (key == "beforeStep") && key != "onTurnEnd" {
            continue;
        }
        let current = js.variadic(&hooks, move |js, receiver, args| js.opt_call(&receiver, key, args))?;
        js.set_static(&copy, key, &current)?;
    }
    js.set_static(&options, "hooks", &copy)?;
    Ok(options)
}

/// `typeof value`, with `null` apart from the objects.
pub(super) fn tag<J: Js>(js: J, value: &J::Value) -> JsResult<J, &'static str> {
    if js.type_of(value) == Type::Null {
        return Ok("null");
    }
    type_name(js, value)
}

/// A scalar with its tag. Objects and symbols stay opaque: no user method runs.
pub(super) fn limit<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let tag = tag(js, &value)?;
    let mut fact = vec![js.string(tag)];
    match tag {
        "boolean" | "string" => fact.push(value),
        "number" if js.numeric(&value).is_some_and(f64::is_finite) => fact.push(value),
        "number" | "bigint" => fact.push(js.global_call("String", &[value])?),
        _ => {}
    }
    js.array(&fact)
}

/// The hook events of one source. An event with a list reports each `async` flag.
fn events<J: Js>(js: J, source: J::Value) -> JsResult<J> {
    let mut facts = Vec::new();
    for entry in js.elements(&js.call_static(&js.global_value("Object")?, "entries", &[source])?)? {
        let [name, rows] = js.read_slots(&entry, ["0", "1"])?;
        let flags = if js.is_array(&rows)? {
            let read = js.function(move |[row, ..]| limit(js, js.get_static(&row, "async")?))?;
            js.call_static(&rows, "map", &[read])?
        } else {
            js.null()
        };
        facts.push(js.array(&[name, flags])?);
    }
    js.array(&facts)
}

/// Compare the hooks, interceptors and approvals of a worker with its lead.
pub(super) fn guards<J: Js>(js: J, [lead, common, worker]: [J::Value; 3]) -> JsResult<J> {
    let mut known = Vec::new();
    let mut add = |hooks| {
        iterable::for_each(js, &sources(js, hooks)?, |source| {
            known.push(source);
            Ok(())
        })
    };
    add(common)?;
    add(js.opt_get_static(&worker, "lifecycleHooks")?)?;
    let known = js.new_instance("Set", &[js.array(&known)?])?;
    let read = js.function(move |[source, ..]| js.array(&[source.clone(), events(js, source)?]))?;
    // User hook iterators run before either guard lookup. The shared flags wait
    // until both comparisons, also when a user list overrides `map`.
    let hooks = js.call_static(&sources(js, js.get_static(&lead, "lifecycleHooks")?)?, "map", &[read])?;
    let interceptors = js.get_static(&lead, "interceptors")?;
    let approvals = js.get_static(&lead, "approvals")?;
    let facts = js.record_static(&[
        ("interceptors", js.opt_get_static(&interceptors, "length")?),
        (
            "sameInterceptors",
            js.boolean(js.equal(&interceptors, &js.opt_get_static(&worker, "interceptors")?)),
        ),
        ("approvals", js.boolean(!js.is_undefined(&approvals))),
        (
            "sameApprovals",
            js.boolean(js.equal(&approvals, &js.opt_get_static(&worker, "approvals")?)),
        ),
        ("hooks", shared(js, &hooks, &known)?),
    ])?;
    worker_policy(js, "teamPortWorkerGuards", &encode(js, facts)?)
}

fn shared<J: Js>(js: J, hooks: &J::Value, known: &J::Value) -> JsResult<J> {
    let pair = js.variadic(known, |js, known, args| {
        let row = args.first().cloned().unwrap_or_else(|| js.undefined());
        let [source, facts] = js.read_slots(&row, ["0", "1"])?;
        js.array(&[js.call_static(&known, "has", from_ref(&source))?, facts])
    })?;
    js.call_static(hooks, "map", &[pair])
}
