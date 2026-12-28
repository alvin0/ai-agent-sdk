//! Admit only bounded own data. In particular no store accessors run.
use super::{Js, JsResult, Type};

fn invalid<J: Js>(js: J) -> J::Error {
    js.error("TypeError", "Invalid memory store result")
}

fn field<J: Js>(js: J, value: &J::Value, key: &str, optional: bool) -> JsResult<J> {
    let row = js.descriptor(value, &js.string(key))?;
    if optional && js.is_undefined(&row) {
        return Ok(row);
    }
    if js.is_undefined(&row) || !js.has(&row, "value")? {
        return Err(invalid(js));
    }
    js.get_static(&row, "value")
}
fn check<J: Js>(js: J, value: &J::Value) -> JsResult<J, ()> {
    if js.type_of(value) != Type::Object || js.is_array(value)? {
        return Err(invalid(js));
    }
    Ok(())
}
fn snapshot<J: Js>(js: J, value: &J::Value, max: &J::Value) -> JsResult<J> {
    check(js, value)?;
    let version = field(js, value, "version", false)?;
    let items = field(js, value, "items", false)?;
    if !js.equal(&version, &js.number(1.0)) || !js.is_array(&items)? {
        return Err(invalid(js));
    }
    let length = js
        .numeric(&field(js, &items, "length", false)?)
        .ok_or_else(|| invalid(js))?;
    if !crate::accounting::is_safe_integer(length) || length < 0.0 || length > js.numeric(max).unwrap_or(f64::NAN) {
        return Err(invalid(js));
    }
    let mut rows = Vec::new();
    let mut index = 0u32;
    while f64::from(index) < length {
        let item = field(js, &items, &index.to_string(), false)?;
        check(js, &item)?;
        let mut fields = Vec::new();
        for key in ["id", "kind", "content", "createdAt", "updatedAt"] {
            let v = field(js, &item, key, false)?;
            if js.type_of(&v) != Type::String {
                return Err(invalid(js));
            }
            fields.push((key, v));
        }
        rows.push(js.record_static(&fields)?);
        index = index.checked_add(1).ok_or_else(|| invalid(js))?;
    }
    let objective = field(js, value, "explicitOriginalObjective", true)?;
    if !js.is_undefined(&objective) && !js.equal(&objective, &js.boolean(true)) {
        return Err(invalid(js));
    }
    js.record_static(&[
        ("version", version),
        ("items", js.array(&rows)?),
        ("explicitOriginalObjective", objective),
    ])
}
fn result<J: Js>(js: J, value: J::Value, load: bool, request: &J::Value) -> JsResult<J> {
    if load && js.is_undefined(&value) {
        return js.record_static(&[("status", js.string("not-found"))]);
    }
    check(js, &value)?;
    let keys = js.call_static(&js.global_value("Reflect")?, "ownKeys", std::slice::from_ref(&value))?;
    for key in js.elements(&keys)? {
        match js.text(&key).as_deref() {
            Some("revision") => {}
            Some("snapshot") if load => {}
            _ => return Err(invalid(js)),
        }
    }
    let revision = field(js, &value, "revision", false)?;
    if js.type_of(&revision) != Type::String {
        return Err(invalid(js));
    }
    let result = js.record_static(&[
        ("status", js.string(if load { "loaded" } else { "committed" })),
        ("revision", revision),
    ])?;
    if load {
        let value = field(js, &value, "snapshot", false)?;
        let data = snapshot(js, &value, &js.get_static(request, "maxItems")?)?;
        js.extend(&result, &[("snapshot", data.clone())])?;
    }
    Ok(result)
}
pub(super) fn complete<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let request = js.get_static(args, "1")?;
    let load = js.equal(&js.get_static(&request, "action")?, &js.string("load"));
    let data = if js.truthy(&js.get_static(args, "2")?) {
        Some(result(js, js.get_static(args, "3")?, load, &request)?)
    } else {
        None
    };
    let result = match data {
        Some(data) => data,
        None => js.record_static(&[("status", js.string("failed")), ("facts", js.get_static(args, "3")?)])?,
    };
    js.record_static(&[
        (
            "kind",
            js.string(if load { "memoryStoreLoaded" } else { "memoryStoreSaved" }),
        ),
        ("id", js.get_static(&request, "id")?),
        ("result", result),
    ])
}

pub(super) fn descriptor<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let capture = js.get_static(args, "1")?;
    if js.is_undefined(&capture) {
        return Ok(capture);
    }
    let binding = js.get_static(&capture, "binding")?;
    let timeout = js.get_static(&capture, "timeoutMs")?;
    let scope = js.get_static(&binding, "scope")?;
    let (kind, key) = if js.equal(&js.get_static(&scope, "kind")?, &js.string("fixed")) {
        ("fixed", "key")
    } else {
        ("conversation", "namespace")
    };
    let scope = js.record_static(&[
        ("kind", js.string(kind)),
        (key, js.get_static(&js.get_static(&binding, "scope")?, key)?),
    ])?;
    let descriptor = js.record_static(&[
        ("bindingId", js.get_static(&binding, "bindingId")?),
        ("requirement", js.get_static(&binding, "requirement")?),
        ("scope", scope),
        ("timeoutMs", timeout),
    ])?;
    js.record_static(&[("store", js.get_static(&binding, "store")?), ("descriptor", descriptor)])
}

fn store_input<J: Js>(
    js: J,
    request: &J::Value,
    signal: &J::Value,
    ports: (&J::Value, &J::Value),
) -> JsResult<J, (&'static str, J::Value)> {
    use super::live::invoke;
    let (decoder, ports) = ports;
    let key = js.get_static(request, "key")?;
    let (method, input) = if js.equal(&js.get_static(request, "action")?, &js.string("load")) {
        ("load", key)
    } else {
        let input = js.get_static(request, "input")?;
        let revision = js.get_static(&input, "expectedRevision")?;
        let snap = invoke(
            js,
            (decoder, ports),
            "deepFreeze",
            &[js.get_static(&input, "snapshot")?],
        )?;
        let data = js.record_static(&[("key", key), ("expectedRevision", revision), ("snapshot", snap)])?;
        let frozen = js.call_static(&js.global_value("Object")?, "freeze", &[data])?;
        js.call_static(signal, "throwIfAborted", &[])?;
        ("commit", frozen)
    };
    Ok((method, input))
}
/// What the log of a run says about its own memory store. The store of a team has none.
struct Evidence<J: Js> {
    js: J,
    load: bool,
    logger: J::Value,
    operation: J::Value,
    fields: J::Value,
}

impl<J: Js> Evidence<J> {
    fn open(js: J, request: &J::Value, [store, logger, begin]: [J::Value; 3]) -> JsResult<J, Option<Self>> {
        let [binding, action] = js.read_slots(request, ["bindingId", "action"])?;
        if js.is_undefined(&binding) {
            return Ok(None);
        }
        let family = js.string("core-memory-store");
        let operation = js.invoke(&begin, &js.undefined(), &[logger.clone(), family, action.clone()])?;
        let fields = js.record_static(&[
            ("memoryStoreId", js.get_static(&store, "id")?),
            ("memoryBindingId", binding),
            ("action", action.clone()),
        ])?;
        Ok(Some(Self {
            js,
            load: js.equal(&action, &js.string("load")),
            logger,
            operation,
            fields,
        }))
    }

    fn note(&self, level: &'static str, stage: &str, detail: &[(&'static str, J::Value)]) -> JsResult<J, ()> {
        let js = self.js;
        let fields = js.object()?;
        js.spread(&fields, self.fields.clone())?;
        js.extend(&fields, detail)?;
        let action = if self.load { "load" } else { "commit" };
        let text = js.string(&format!("Memory {action} {stage}"));
        js.call_static(&self.logger, level, &[text, fields]).map(drop)
    }

    /// The engine decides about the answer. The log follows that decision.
    fn settle(&self, reply: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let result = js.get_static(reply, "result")?;
        let answer = js.text(&js.stringify(result.clone())?).unwrap_or_default();
        let Some((code, aborted)) = crate::run_engine::memory_refusal(self.load, &answer) else {
            let outcome = [("outcome", js.get_static(&result, "status")?)];
            self.note("info", "completed", if self.load { &outcome } else { &[] })?;
            return js.call_static(&self.operation, "success", &[]).map(drop);
        };
        let code = [("code", js.string(code))];
        if aborted {
            js.call_static(&self.operation, "abort", &[])?;
        } else {
            js.call_static(&self.operation, "fail", &[js.record_static(&code)?])?;
        }
        self.note("error", "failed", &code)
    }
}

/// The reply for a store that failed or did not answer in time.
fn unanswered<J: Js>(js: J, request: J::Value, ([caller, signal], dispatched): ([&J::Value; 2], bool)) -> JsResult<J> {
    let facts = js.record_static(&[
        ("callerAborted", js.get_static(caller, "aborted")?),
        ("operationAborted", js.get_static(signal, "aborted")?),
        ("dispatched", js.boolean(dispatched)),
    ])?;
    complete(js, &js.array(&[js.undefined(), request, js.boolean(false), facts])?)
}

// Keep the cancellation contender alive even when a synchronous getter or
// callback throws. A commit counts as dispatched only after its input freezes.
pub(super) fn perform<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    use super::live::invoke;
    use crate::js_glue::promise::{Deferred, promise};
    let args = args.clone();
    promise(js, move |scope| async move {
        let at = |k| js.get_static(&args, k);
        let request = at("1")?;
        let caller = at("3")?;
        let decoder = at("5")?;
        let ports = at("6")?;
        let begin = js.get_static(&ports, "beginCoreCapabilityOperation")?;
        let evidence = Evidence::open(js, &request, [at("2")?, at("4")?, begin])?;
        let timer = invoke(
            js,
            (&decoder, &ports),
            "timedScope",
            &[caller.clone(), js.get_static(&request, "timeoutMs")?],
        )?;
        let signal = js.get_static(&timer, "signal")?;
        let mut dispatched = false;
        let run = async {
            js.call_static(&signal, "throwIfAborted", &[])?;
            if let Some(evidence) = &evidence {
                evidence.note("info", "started", &[])?;
            }
            let cancel = js.call_static(&timer, "cancellation", &[])?;
            let options = js.record_static(&[("signal", signal.clone()), ("logger", at("4")?)])?;
            let task = Deferred::new(js)?;
            let dispatch = (|| {
                let (method, input) = store_input(js, &request, &signal, (&decoder, &ports))?;
                dispatched = true;
                invoke(js, (&decoder, &at("2")?), method, &[input, options])
            })();
            match dispatch {
                Ok(v) => js.invoke(&task.resolve, &js.undefined(), &[v])?,
                Err(e) => js.invoke(&task.reject, &js.undefined(), &[js.caught(e)?])?,
            };
            let race = js.call_static(
                &js.global_value("Promise")?,
                "race",
                &[js.array(&[task.promise, cancel])?],
            );
            let value = scope.wait_result(race).await?;
            js.call_static(&signal, "throwIfAborted", &[])?;
            complete(
                js,
                &js.array(&[js.undefined(), request.clone(), js.boolean(true), value])?,
            )
        }
        .await;
        let reply = run.or_else(|_| unanswered(js, request, ([&caller, &signal], dispatched)));
        js.call_static(&timer, "close", &[])?;
        let reply = reply?;
        if let Some(evidence) = evidence {
            evidence.settle(&reply)?;
        }
        Ok(reply)
    })
}
