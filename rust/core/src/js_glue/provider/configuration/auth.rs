use super::super::values::{Handles, entries, from_entries, js_value, json_value, policy};
use crate::js_glue::{Js, JsResult, Type, promise::promise};
use serde_json::{Map, Value, json};
use std::{cell::RefCell, rc::Rc};

pub(in crate::js_glue::provider) fn auth<J: Js>(js: J, action: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let [first, second, third, fourth] = [
        js.get_static(&args, "0")?,
        js.get_static(&args, "1")?,
        js.get_static(&args, "2")?,
        js.get_static(&args, "3")?,
    ];
    match action {
        "authUnion" => union(js, &hooks, js.elements(&first)?, second),
        "authCredential" => credential(js, hooks, [first, second, third, fourth]),
        "authScheme" => scheme(js, hooks, [first, second, third, fourth]),
        _ => {
            let schemes = js.get_static(&js.get_static(&first, "options")?, "auth")?;
            effects(js, hooks, [first, second, third, fourth], schemes)
        }
    }
}

fn union<J: Js>(js: J, hooks: &J::Value, entries_in: Vec<J::Value>, kind: J::Value) -> JsResult<J> {
    let mut handles = Handles::new(js)?;
    let input = entries_in
        .into_iter()
        .map(|entry| handles.put(entry))
        .collect::<JsResult<J, Vec<_>>>()?;
    let out = policy((js, hooks), "unionAuth", &json!([input, js.text(&kind)]), |_, id| {
        let mut fields = Map::new();
        for pair in entries(js, handles.get(&id))? {
            let key = js.get_static(&pair, "0")?;
            let value = js.get_static(&pair, "1")?;
            fields.insert(js.text(&key).unwrap_or_default(), handles.put(value)?);
        }
        Ok(Value::Object(fields))
    })?;
    let mut pairs = Vec::new();
    for (key, id) in out.as_object().into_iter().flatten() {
        pairs.push(js.array(&[js.string(key), handles.get(id)])?);
    }
    from_entries(js, &pairs)
}

fn credential<J: Js>(js: J, hooks: J::Value, [source, name, label, context]: [J::Value; 4]) -> JsResult<J> {
    promise(js, |scope| async move {
        let signal = js.get_static(&context, "signal")?;
        let context = js.get_static(&context, "context")?;
        let value = if js.type_of(&source) == Type::Function {
            scope
                .wait_result(js.invoke(&source, &js.undefined(), &[signal, context]))
                .await?
        } else {
            source
        };
        let value = if js.type_of(&value) == Type::String {
            value
        } else {
            js.call_static(&value, "trim", &[])?
        };
        let facts = js.array(&[value, name, label])?;
        let result = policy((js, &hooks), "credential", &json_value(js, facts)?, |_, _| {
            Ok(Value::Null)
        })?;
        js_value(js, &result)
    })
}

struct Scheme<J: Js> {
    js: J,
    hooks: J::Value,
    host: J::Value,
    auth: J::Value,
    provider: J::Value,
    scope: J::Value,
}

impl<J: Js> Scheme<J> {
    fn observed(&self, invoke: J::Value, context: J::Value) -> JsResult<J> {
        self.js.call_static(
            &self.hooks,
            "observeCredentialOperation",
            &[context, self.provider.clone(), self.js.string("resolve"), invoke],
        )
    }

    fn dynamic(&self, signal: J::Value, context: J::Value) -> JsResult<J> {
        let js = self.js;
        let args = [signal, context.clone(), self.provider.clone()];
        if js.nullish(&context) {
            return js.call_static(&self.auth, "resolve", &args);
        }
        let auth = self.auth.clone();
        let invoke = js.function(move |_| js.call_static(&auth, "resolve", &args))?;
        self.observed(invoke, context)
    }

    fn resolve(self) -> JsResult<J> {
        let js = self.js;
        promise(js, |scope| async move {
            let signal = js.get_static(&self.scope, "signal")?;
            let context = js.get_static(&self.scope, "context")?;
            if js.equal(&js.get_static(&self.auth, "kind")?, &js.string("dynamic")) {
                let headers = scope.wait_result(self.dynamic(signal, context)).await?;
                return js.record_static(&[("headers", headers), ("query", js.object()?)]);
            }
            let kind = js.get_static(&self.auth, "kind")?;
            let fields = js.array(&[
                kind.clone(),
                js.get_static(&self.auth, "name")?,
                js.get_static(&self.auth, "label")?,
            ])?;
            let plan = policy((js, &self.hooks), "authPlan", &json_value(js, fields)?, |_, _| {
                Ok(Value::Null)
            })?;
            let result = if plan.is_null() {
                json!([js.text(&kind)])
            } else {
                let invocation = self.credential_request(&plan)?;
                let value = scope.wait_result(self.observed(invocation, context)).await?;
                json_value(js, js.array(&[kind, js.get_static(&self.auth, "name")?, value])?)?
            };
            let result = policy((js, &self.hooks), "authValue", &result, |_, _| Ok(Value::Null))?;
            js_value(js, &result)
        })
    }

    fn credential_request(&self, plan: &Value) -> JsResult<J> {
        let js = self.js;
        let field = plan.get("field").and_then(Value::as_str).unwrap_or_default().to_owned();
        let label = js.string(plan.get("label").and_then(Value::as_str).unwrap_or_default());
        let hooks = self.hooks.clone();
        let auth = self.auth.clone();
        let host = self.host.clone();
        let scope = self.scope.clone();
        js.function(move |_| {
            credential(
                js,
                hooks.clone(),
                [
                    js.get(&auth, &field)?,
                    js.get_static(&host, "displayName")?,
                    label.clone(),
                    scope.clone(),
                ],
            )
        })
    }
}

pub(in crate::js_glue::provider) fn scheme<J: Js>(
    js: J,
    hooks: J::Value,
    [host, auth, provider, scope]: [J::Value; 4],
) -> JsResult<J> {
    Scheme {
        js,
        hooks,
        host,
        auth,
        provider,
        scope,
    }
    .resolve()
}

pub(in crate::js_glue::provider) fn effects<J: Js>(
    js: J,
    hooks: J::Value,
    [host, provider, signal, context]: [J::Value; 4],
    auth: J::Value,
) -> JsResult<J> {
    let schemes = if super::super::values::is_array(js, &auth)? {
        auth
    } else {
        js.array(&[auth])?
    };
    let count = js.get_static(&schemes, "length")?;
    let entries = Rc::new(RefCell::new(Vec::new()));
    let captured = Rc::clone(&entries);
    let resolve_hooks = hooks.clone();
    let resolve = js.function(move |[index, _, _]| {
        let entries = Rc::clone(&captured);
        let signal = signal.clone();
        let context = context.clone();
        let invocation = js
            .call(&js.global_value("Reflect")?, "get", &[schemes.clone(), index])
            .and_then(|auth| {
                scheme(
                    js,
                    resolve_hooks.clone(),
                    [
                        host.clone(),
                        auth,
                        provider.clone(),
                        js.record_static(&[("signal", signal), ("context", context)])?,
                    ],
                )
            });
        promise(js, |scope| async move {
            let result = scope.wait_result(invocation).await?;
            let mut entries = entries.borrow_mut();
            let index =
                u32::try_from(entries.len()).map_err(|_| js.error("RangeError", "Too many HTTP auth results"))?;
            entries.push(result);
            Ok(js.number(f64::from(index)))
        })
    })?;
    let collect = js.function(move |[resolved, _, _]| collect(js, &hooks, &entries, &resolved))?;
    js.record_static(&[("count", count), ("scheme", resolve), ("collect", collect)])
}

fn collect<J: Js>(js: J, hooks: &J::Value, entries: &RefCell<Vec<J::Value>>, resolved: &J::Value) -> JsResult<J> {
    let resolved = js.elements(resolved)?;
    let indices = json_value(js, js.array(&resolved)?)?;
    let selected = {
        let entries = entries.borrow();
        indices
            .as_array()
            .into_iter()
            .flatten()
            .map(|id| {
                id.as_u64()
                    .and_then(|id| usize::try_from(id).ok())
                    .and_then(|id| entries.get(id))
                    .cloned()
                    .unwrap_or_else(|| js.undefined())
            })
            .collect::<Vec<_>>()
    };
    let resolved = |field: &str, name: &str| {
        let parts = selected
            .iter()
            .map(|value| js.get(value, field))
            .collect::<JsResult<J, Vec<_>>>()?;
        union(js, hooks, parts, js.string(name))
    };
    js.record_static(&[
        ("headers", resolved("headers", "header")?),
        ("query", resolved("query", "query param")?),
    ])
}
