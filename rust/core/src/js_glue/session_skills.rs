use super::{
    Js, JsResult,
    callback::CallbackScope,
    iterable,
    promise::{Scope, promise},
    session::freeze,
    session_hooks::legacy_skill,
    sync_policy::{self, at},
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mode = js.get(args, "0")?;
    let definition = js.get(args, "1")?;
    let catalog = js.get(args, "2")?;
    let hooks = js.get(args, "5")?;
    if js.equal(&mode, &js.string("capture")) {
        return capture(js, &definition, &catalog, &hooks);
    }
    let preparation = Preparation {
        js,
        definition,
        catalog,
        pending: js.get(args, "3")?,
        context: js.get(args, "4")?,
        state: js.object()?,
        hooks,
    };
    promise(js, |scope| async move { preparation.run(&scope).await })
}

fn capture<J: Js>(js: J, skills: &J::Value, catalog: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let values = js.opt_get_static(skills, "activated")?;
    let source = if js.nullish(&values) {
        js.array(&[])?
    } else {
        iterable::collect(js, &values)?
    };
    let captured = js.array(&[])?;
    let input = json!({
        "count": sync_policy::encode(js, js.get_static(&source, "length")?)?,
        "hasCatalog": !js.is_undefined(catalog),
    });
    sync_policy::run_with::<J>(
        (crate::agent_policy::dispatch, "sessionCaptureSkills", &input),
        |effect, index| {
            let value = at(js, &source, index.clone())?;
            match effect {
                "isReference" => return Ok(json!(is_reference(js, &value)?)),
                "isCapturedReference" => return Ok(json!(is_reference(js, &at(js, &captured, index)?)?)),
                "captureReference" => {
                    let value = js.invoke(
                        &js.get_static(hooks, "captureSkillReference")?,
                        &js.undefined(),
                        &[value],
                    )?;
                    js.call_static(&captured, "push", &[value])?;
                }
                "captureLegacy" => {
                    js.call_static(&captured, "push", &[legacy_skill(js, &value)?])?;
                }
                _ => {
                    js.call_static(catalog, "validateReferenceOwner", &[at(js, &captured, index)?])?;
                }
            }
            Ok(Value::Null)
        },
        |fault| {
            if fault.name != "SKILL_REFERENCE_INVALID" {
                return sync_policy::default_fault(js, fault);
            }
            match js.get_static(hooks, "AgentSdkError").and_then(|ctor| {
                js.construct(
                    &ctor,
                    &[js.string(&fault.message), js.string("SKILL_REFERENCE_INVALID")],
                )
            }) {
                Ok(value) => js.throw(value),
                Err(error) => error,
            }
        },
    )?;
    freeze(js, captured)
}

fn is_reference<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(!js.is_undefined(&js.get_static(value, "catalogRevision")?))
}

#[derive(Clone)]
struct Preparation<J: Js> {
    js: J,
    definition: J::Value,
    catalog: J::Value,
    pending: J::Value,
    context: J::Value,
    state: J::Value,
    hooks: J::Value,
}

impl<J: Js> Preparation<J> {
    async fn run(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        for key in ["skillLookup", "clearPending", "signal", "accounting"] {
            js.set_static(&self.state, key, &js.get_static(&self.context, key)?)?;
        }
        let count = js.get_static(&self.pending, "length")?;
        let mut lifetime = CallbackScope::new(js);
        let callbacks = js.object()?;
        for name in [
            "begin",
            "hasCatalog",
            "agentId",
            "throw",
            "isReference",
            "validateOwner",
            "discover",
            "restoreReference",
            "legacyFacts",
            "activate",
            "clearPending",
            "clearActivations",
            "aborted",
            "finish",
        ] {
            let preparation = self.clone();
            let callback = lifetime.function(move |[value, _, _]| preparation.effect(name, value))?;
            js.set_static(&callbacks, name, &callback)?;
        }
        let preparation = self.clone();
        let failure = lifetime.function(move |[value, _, resolve]| preparation.failure(&value, &resolve))?;
        let failures = js.new_instance("Map", &[])?;
        js.call_static(&failures, "set", &[js.string("finishFailure"), failure])?;
        let options = js.record(&[("opaqueErrors", js.boolean(true)), ("errorCallbacks", failures)])?;
        let task = js.get_static(&self.hooks, "agentDefinitionTask")?;
        scope
            .wait_result(js.invoke(
                &task,
                &js.undefined(),
                &[
                    js.string("sessionPrepareSkills"),
                    js.record(&[("count", count)])?,
                    callbacks,
                    options,
                ],
            ))
            .await
    }

    fn state(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }

    fn value(&self, key: J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.js.global_value("Reflect")?, "get", &[self.pending.clone(), key])
    }

    fn effect(&self, name: &'static str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "begin" => self.begin(),
            "hasCatalog" => Ok(js.boolean(!js.is_undefined(&self.catalog))),
            "agentId" => js.get_static(&self.definition, "id"),
            "throw" => Err(js.throw(js.new_instance("Error", &[value])?)),
            "isReference" => Ok(js.boolean(is_reference(js, &self.value(value)?)?)),
            "validateOwner" => js.call_static(&self.catalog, "validateReferenceOwner", &[self.value(value)?]),
            "legacyFacts" => self.legacy_facts(&self.value(value)?),
            "clearPending" => js.invoke(&self.state("clearPending")?, &js.undefined(), &[]),
            "clearActivations" => js.opt_call(&self.catalog, "clearActivations", &[]),
            "aborted" => js.get_static(&self.state("operationSignal")?, "aborted"),
            "finish" => self.finish(js.string("success"), None),
            _ => {
                let preparation = self.clone();
                promise(js, |scope| async move { preparation.wait(&scope, name, value).await })
            }
        }
    }

    fn begin(&self) -> JsResult<J> {
        let js = self.js;
        let operation = js.opt_call(
            &self.state("accounting")?,
            "startOperation",
            &[
                js.string("skill"),
                js.record(&[("data", js.record(&[("action", js.string("discover-and-restore"))])?)])?,
            ],
        )?;
        js.set_static(&self.state, "operation", &operation)?;
        let timeout = js.get_static(&js.get_static(&self.definition, "skillOptions")?, "operationTimeoutMs")?;
        let signal = self.state("signal")?;
        let mut signals = Vec::new();
        if !js.is_undefined(&timeout) {
            signals.push(js.call_static(&js.global_value("AbortSignal")?, "timeout", &[timeout])?);
        }
        if !js.is_undefined(&signal) {
            signals.push(signal);
        }
        js.set_static(&self.state, "operationSignal", &js.combine_abort_signals(&signals)?)?;
        Ok(js.undefined())
    }

    async fn wait(&self, scope: &Scope<J>, name: &str, value: J::Value) -> JsResult<J> {
        let js = self.js;
        if name == "discover" {
            let lookup = js.invoke(
                &self.state("skillLookup")?,
                &js.undefined(),
                &[self.state("operationSignal")?],
            )?;
            js.set_static(&self.state, "lookup", &lookup)?;
            scope
                .wait_result(js.call_static(&self.catalog, "discover", &[lookup]))
                .await?;
            return Ok(js.undefined());
        }
        let item = self.value(value)?;
        let item = if name == "activate" {
            js.get_static(&item, "id")?
        } else {
            item
        };
        let lookup = self.state("lookup")?;
        let result = scope.wait_result(js.call(&self.catalog, name, &[item, lookup])).await?;
        if name == "activate" {
            Ok(js.boolean(!js.is_undefined(&result)))
        } else {
            Ok(js.undefined())
        }
    }

    fn legacy_facts(&self, activation: &J::Value) -> JsResult<J> {
        let js = self.js;
        let captured = activation.clone();
        let find = js.function(move |[candidate, _, _]| {
            Ok(js.boolean(js.equal(&js.get_static(&candidate, "id")?, &js.get_static(&captured, "id")?)))
        })?;
        let summary = js.call_static(&js.call_static(&self.catalog, "summaries", &[])?, "find", &[find])?;
        let available = !js.is_undefined(&summary);
        let owner = available
            && js.equal(
                &js.get_static(&summary, "provider")?,
                &js.get_static(activation, "provider")?,
            )
            && js.equal(
                &js.get_static(&summary, "source")?,
                &js.get_static(activation, "source")?,
            );
        let id = js.get_static(activation, "id")?;
        let resources = owner
            && js.truthy(&js.invoke(
                &js.get_static(&self.hooks, "sameSkillResource")?,
                &js.undefined(),
                &[summary, activation.clone()],
            )?);
        js.record(&[
            ("id", id),
            ("available", js.boolean(available)),
            ("owner", js.boolean(owner)),
            ("resource", js.boolean(resources)),
        ])
    }

    fn failure(&self, value: &J::Value, resolve: &J::Value) -> JsResult<J> {
        let js = self.js;
        if js.is_undefined(&self.state("operation")?) {
            return Ok(js.undefined());
        }
        let error = js.invoke(resolve, &js.undefined(), &[js.get_static(value, "error")?])?;
        self.finish(js.get_static(value, "status")?, Some(error))
    }

    fn finish(&self, status: J::Value, error: Option<J::Value>) -> JsResult<J> {
        let js = self.js;
        let operation = self.state("operation")?;
        if !js.is_undefined(&operation) {
            let mut args = vec![operation, status];
            if let Some(error) = error {
                args.push(js.record(&[("error", error)])?);
            }
            js.opt_call(&self.state("accounting")?, "endOperation", &args)?;
        }
        Ok(js.undefined())
    }
}
