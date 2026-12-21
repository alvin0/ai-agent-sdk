//! One synchronous handoff across the Copilot / HTTP package boundary.
//! No public flag grants access to this path. The factory receives a fresh
//! object and the admission is consumed only for that exact object. A nested
//! construction shadows its caller and restores the prior slot on unwind.
use crate::js_glue::{Js, JsResult};
use std::{any::Any, cell::Cell, cell::RefCell, collections::BTreeMap, rc::Rc};

type Slot = Option<Box<dyn Any>>;
thread_local! {
    static INSTALL: RefCell<Slot> = const { RefCell::new(None) };
}
struct Restore(Slot);
impl Drop for Restore {
    fn drop(&mut self) {
        INSTALL.replace(self.0.take());
    }
}

pub(super) struct Admission<V> {
    source: V,
    direct: Rc<Cell<bool>>,
    pub fields: BTreeMap<String, V>,
}

pub(super) fn install<J: Js>(
    js: J,
    hooks: &J::Value,
    fields: BTreeMap<String, J::Value>,
    direct: Rc<Cell<bool>>,
) -> JsResult<J> {
    if !fields.contains_key("requestLogger")
        && !fields.contains_key("responseLogger")
        && let Some(http) = super::copilot_factory::resolve(js, hooks)?
    {
        direct.set(true);
        return super::configuration::runtime::install_copilot(js, &http, fields);
    }
    // A second package copy may run in a separate WASM instance. Keep
    // the ordinary factory input complete for that case and custom loggers.
    let pairs = fields
        .iter()
        .map(|(key, value)| (key.as_str(), value.clone()))
        .collect::<Vec<_>>();
    let source = js.record(&pairs)?;
    if fields.contains_key("requestLogger") || fields.contains_key("responseLogger") {
        return js.call_static(hooks, "createRuntimeHttpProvider", &[source]);
    }
    let admission = Admission {
        source: source.clone(),
        fields,
        direct,
    };
    let _guard = Restore(INSTALL.replace(Some(Box::new(admission))));
    js.call_static(hooks, "createRuntimeHttpProvider", &[source])
}

pub(super) fn take<J: Js>(js: J, source: &J::Value) -> Option<Admission<J::Value>> {
    let pending = INSTALL.take()?;
    if pending
        .downcast_ref::<Admission<J::Value>>()
        .is_some_and(|capture| js.equal(source, &capture.source))
    {
        return pending.downcast::<Admission<J::Value>>().ok().map(|capture| {
            capture.direct.set(true);
            *capture
        });
    }
    INSTALL.replace(Some(pending));
    None
}

// The internal dual protocol already binds the route-specific functions and
// attaches the body/codec markers. Only an exact synchronous handoff to the
// matching runtime may skip the public, descriptor-based method capture.
struct Bound<V> {
    source: V,
    module: V,
}

pub(super) fn define_bound<J: Js>(js: J, module: J::Value, source: J::Value) -> JsResult<J> {
    let bound = Bound {
        source: source.clone(),
        module: module.clone(),
    };
    let _guard = Restore(INSTALL.replace(Some(Box::new(bound))));
    js.call_static(&module, "defineWireProtocol", &[source])
}

pub(super) fn take_bound<J: Js>(js: J, source: &J::Value) -> Option<J::Value> {
    let pending = INSTALL.take()?;
    if let Some(bound) = pending.downcast_ref::<Bound<J::Value>>()
        && js.equal(source, &bound.source)
    {
        return Some(bound.module.clone());
    }
    INSTALL.replace(Some(pending));
    None
}

// Only an SDK-created dynamic resolver and its frozen transport defaults
// qualify. A projected fixed catalog uses installed.ts's own admission.
struct Validated<V> {
    source: V,
    fields: Vec<(&'static str, V)>,
}

pub(super) fn create<J: Js>(js: J, hooks: &J::Value, fields: Vec<(&'static str, J::Value)>) -> JsResult<J> {
    let source = js.record_static(&fields)?;
    if fields.iter().any(|(name, _)| *name == "models") {
        return js.call_static(hooks, "createHttpProvider", &[source]);
    }
    let validated = Validated {
        source: source.clone(),
        fields,
    };
    let _guard = Restore(INSTALL.replace(Some(Box::new(validated))));
    js.call_static(hooks, "createHttpProvider", &[source])
}

fn snapshot<J: Js>(js: J, source: &J::Value, hooks: &J::Value) -> JsResult<J, Option<J::Value>> {
    let Some(pending) = INSTALL.take() else { return Ok(None) };
    let validated = match pending.downcast::<Validated<J::Value>>() {
        Ok(validated) => validated,
        Err(other) => {
            INSTALL.replace(Some(other));
            return Ok(None);
        }
    };
    if !js.equal(source, &validated.source) {
        INSTALL.replace(Some(validated));
        return Ok(None);
    }
    // Inherited properties can be observable even on a private literal.
    for name in ["models", "headers", "query", "body"] {
        if js.has(source, name)? {
            return Ok(None);
        }
    }
    let mut fields = validated.fields;
    let bounds = super::values::policy(
        (js, hooks),
        "configuration",
        &serde_json::json!([null, true]),
        |kind, key| match kind {
            "option" => super::transport_config::option(js, source, &key),
            "models" | "spread" | "auth" | "records" => Ok(serde_json::Value::Null),
            _ => Err(js.error("TypeError", "Unknown configuration effect")),
        },
    )?;
    for (name, value) in &mut fields {
        if *name == "auth" {
            *value = super::values::freeze(js, js.array(std::slice::from_ref(value))?)?;
        }
    }
    // Overwrite supplied values in place to preserve enumeration order.
    // Missing bounds follow the same order as the configuration policy.
    let mut fields: Vec<(&str, _)> = fields;
    for (key, value) in bounds.as_object().into_iter().flatten() {
        if matches!(key.as_str(), "auth" | "records") {
            continue;
        }
        if let Some((_, field)) = fields.iter_mut().find(|(name, _)| *name == key) {
            *field = super::values::js_value(js, value)?;
        } else {
            fields.push((key, super::values::js_value(js, value)?));
        }
    }
    Ok(Some(super::values::freeze(js, js.record(&fields)?)?))
}

pub(super) fn configured<J: Js>(js: J, source: &J::Value, hooks: &J::Value) -> JsResult<J> {
    match snapshot(js, source, hooks)? {
        Some(options) => Ok(options),
        None => js.call_static(hooks, "snapshotConfiguration", std::slice::from_ref(source)),
    }
}
