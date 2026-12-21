mod scopes;

use super::{Js, JsResult};
use crate::interop::{dependencies_ready, dependent_release_plan};
use crate::io::bridge::policy::Fault;
use crate::js_glue::{callback::call_void, promise::promise};
use serde_json::Value;

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let command = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let scheduling = Scheduling {
        js,
        instance: js.get(&args, "1")?,
        hooks,
    };
    let first = js.get(&args, "2")?;
    let second = js.get(&args, "3")?;
    match command.as_str() {
        "init" => scheduling.init(first),
        "retainWrites" => scheduling.map("set", &[first, js.boolean(true)]),
        "releaseWrites" => scheduling.map("delete", &[first]),
        "resolveDependencies" => scheduling.dependencies(&first),
        "checkWriteScopes" => scheduling.scopes(&first, &second),
        "workerHasWork" => Ok(js.boolean(scheduling.working(&first, &second)?)),
        "dependenciesSettled" => Ok(js.boolean(scheduling.settled(&first, &second)?)),
        "releaseDependents" => promise(js, |scope| async move {
            for worker in scheduling.release_plan(&first)? {
                call_void(js, &scope, "startWorker", || {
                    js.call(&scheduling.host()?, "startWorker", &[worker])
                })
                .await?;
            }
            Ok(js.undefined())
        }),
        _ => Err(js.error("TypeError", "Unknown managed scheduling command")),
    }
}

struct Scheduling<J: Js> {
    js: J,
    instance: J::Value,
    hooks: J::Value,
}

impl<J: Js> Scheduling<J> {
    fn init(&self, host: J::Value) -> JsResult<J> {
        let js = self.js;
        js.set(&self.instance, "host", &host)?;
        js.set(&self.instance, "draining", &js.new_instance("Map", &[])?)?;
        Ok(js.undefined())
    }

    fn host(&self) -> JsResult<J> {
        self.js.get(&self.instance, "host")
    }

    fn map(&self, method: &str, args: &[J::Value]) -> JsResult<J> {
        self.js.call(&self.js.get(&self.instance, "draining")?, method, args)
    }

    fn workers(&self) -> JsResult<J> {
        self.js.get(&self.host()?, "workers")
    }

    fn members(&self) -> JsResult<J> {
        self.js.call(&self.js.get(&self.host()?, "team")?, "members", &[])
    }

    fn policy(&self) -> JsResult<J> {
        self.js.get(&self.js.get(&self.host()?, "options")?, "writeScopePolicy")
    }

    fn dependencies(&self, names: &J::Value) -> JsResult<J> {
        let js = self.js;
        let count = length(js, names)?;
        let value = self.effect_policy(
            "teamManagedDependencies",
            &Value::from(count),
            |fact, input| match fact {
                "validate" => {
                    let name = js.get(names, &input.to_string())?;
                    let name = js.call(&self.hooks, "memberName", &[name])?;
                    encode(js, name)
                }
                _ => {
                    let exists = js.call(&self.workers()?, "has", &[decode(js, &input)?])?;
                    Ok(Value::Bool(js.equal(&exists, &js.boolean(true))))
                }
            },
        )?;
        decode(js, &value)
    }

    fn working(&self, worker: &J::Value, roster: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let value = self.effect_policy("teamManagedWorking", &Value::Null, |fact, _| {
            let working = match fact {
                "running" => js.equal(&js.get(&js.get(worker, "session")?, "isRunning")?, &js.boolean(true)),
                "draining" => js.truthy(&self.map("has", std::slice::from_ref(worker))?),
                "inputs" => js.equal(
                    &js.opt_call(&self.host()?, "hasInputs", std::slice::from_ref(worker))?,
                    &js.boolean(true),
                ),
                _ => self.in_roster(worker, roster)?,
            };
            Ok(Value::Bool(working))
        })?;
        Ok(value == true)
    }

    fn in_roster(&self, worker: &J::Value, roster: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let conversation = || js.get(&js.get(worker, "session")?, "conversationId");
        if !js.nullish(roster) {
            return Ok(js.truthy(&js.call(roster, "has", &[conversation()?])?));
        }
        for member in js.elements(&self.members()?)? {
            if js.equal(&js.get(&member, "name")?, &js.get(&js.get(worker, "request")?, "name")?)
                && js.equal(&js.get(&member, "conversationId")?, &conversation()?)
                && is(js, &js.get(&member, "status")?, "running")
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn settled(&self, workers: &J::Value, writes: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let mut conflicts = None;
        dependencies_ready(length(js, workers)?, |index, fact| {
            let worker = js.get(workers, &index.to_string())?;
            match fact {
                0 => status(js, &worker),
                1 => {
                    let policy = self.policy()?;
                    Ok(u32::from(
                        (js.nullish(&policy) || is(js, &policy, "reject")) && length(js, writes)? > 0,
                    ))
                }
                2 => {
                    let check = scopes::conflicts(&mut conflicts, || scopes::prepare(js, &self.hooks, writes.clone()))?;
                    let other = js.get(&js.get(&worker, "request")?, "writes")?;
                    Ok(u32::from(js.truthy(&js.call(check, "any", &[other])?)))
                }
                _ => Ok(u32::from(self.working(&worker, &js.undefined())?)),
            }
        })
    }

    fn release_plan(&self, finished: &J::Value) -> JsResult<J, Vec<J::Value>> {
        let js = self.js;
        let signal = js.get(&self.host()?, "signal")?;
        if js.truthy(&js.get(&signal, "aborted")?) {
            return Ok(Vec::new());
        }
        let workers = array_from(js, js.call(&self.workers()?, "values", &[])?)?;
        let plan = dependent_release_plan(length(js, &workers)?, |index, fact| {
            let worker = js.get(&workers, &index.to_string())?;
            match fact {
                0 => status(js, &worker),
                1 => Ok(u32::from(js.truthy(&js.get(&worker, "closing")?))),
                2 => Ok(u32::from(js.truthy(&js.call(
                    &js.get(&worker, "dependencies")?,
                    "includes",
                    std::slice::from_ref(finished),
                )?))),
                _ => Ok(u32::from(self.settled(
                    &js.get(&worker, "dependencies")?,
                    &js.get(&js.get(&worker, "request")?, "writes")?,
                )?)),
            }
        })?;
        plan.into_iter()
            .map(|index| js.get(&workers, &index.to_string()))
            .collect()
    }

    fn effect_policy(
        &self,
        name: &str,
        input: &Value,
        mut read: impl FnMut(&str, Value) -> JsResult<J, Value>,
    ) -> JsResult<J, Value> {
        let mut thrown = None;
        crate::team::dispatch(name, input, &mut |kind, value| match read(kind, value) {
            Ok(value) => Ok(value),
            Err(error) => {
                thrown = Some(error);
                Err(Fault {
                    handle: Some(0),
                    ..Fault::new("Error", "Managed scheduling effect failed")
                })
            }
        })
        .map_err(|fault| {
            let js = self.js;
            if fault.handle == Some(0)
                && let Some(error) = thrown
            {
                return error;
            }
            match decode(js, &Value::String(fault.message)).and_then(|message| js.new_instance(fault.name, &[message]))
            {
                Ok(error) => js.throw(error),
                Err(error) => error,
            }
        })
    }
}

fn array_from<J: Js>(js: J, iterable: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Array")?, "from", &[iterable])
}

fn length<J: Js>(js: J, values: &J::Value) -> JsResult<J, u32> {
    js.numeric(&js.get(values, "length")?)
        .and_then(|n| n.to_string().parse().ok())
        .ok_or_else(|| js.error("TypeError", "Invalid team list length"))
}

fn status<J: Js>(js: J, worker: &J::Value) -> JsResult<J, u32> {
    Ok(match js.text(&js.get(worker, "status")?).as_deref() {
        Some("pending") => 0,
        Some("running") => 1,
        Some("completed") => 2,
        Some("failed") => 3,
        Some("closed") => 4,
        _ => u32::MAX,
    })
}

fn is<J: Js>(js: J, value: &J::Value, tag: &str) -> bool {
    js.equal(value, &js.string(tag))
}

pub(super) fn encode<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    let json = js.text(&js.stringify(value)?).unwrap_or_default();
    serde_json::from_str(&crate::js_json_utf16::encode(&json))
        .map_err(|error| js.error("SyntaxError", &error.to_string()))
}

pub(super) fn decode<J: Js>(js: J, value: &Value) -> JsResult<J> {
    js.parse(js.string(&crate::js_json_utf16::decode_with(value.to_string(), true)))
}
