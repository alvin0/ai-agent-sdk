use super::{Js, JsResult, promise::promise, run_task};
use crate::{
    io::bridge::{BridgeTask, SyncEffects, callback_error},
    js_json_utf16,
    sandbox::node::{aliases, bwrap, confined_open::Action, profile, seatbelt},
};
use serde_json::{Value, json};
use std::{cell::RefCell, rc::Rc, slice::from_ref};

mod alias_effects;
mod confined_open;
mod local;
mod node_facades;
mod node_process;
mod node_supervise;
mod runner;
mod seatbelt_effects;
mod surface;

pub fn sandbox_bridge<J: Js>(js: J, method: &str, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let value = match method {
        "openConfinedWrite" => return confined_open::start(js, args, hooks, Action::Open),
        "writeConfinedFile" => return confined_open::start(js, args, hooks, Action::Write),
        "checkSandboxDependencies"
        | "sandboxUnavailableReason"
        | "confinedEnv"
        | "sandboxEnv"
        | "insideSandbox"
        | "sandboxSpawnOptions"
        | "sandboxChildStarted" => return node_facades::dispatch(js, method, &args, &hooks),
        "nodePathResolver" | "nodeTempRoots" | "nodeIsDirectory" | "nodeHardenedPaths" | "nodeDescendants"
        | "nodeTerminate" => return node_process::dispatch(js, method, &args, &hooks),
        "nodeResourceEnforcement" | "nodeSampleTree" | "nodeCpuTime" | "nodeSupervise" => {
            return node_supervise::dispatch(js, method, &args, &hooks);
        }
        "probeRunner" => return runner::probe(js, &args, &hooks),
        "scanAliases" => return alias_effects::scan(js, &args, hooks),
        "localSandbox" => return local::open(js, js.get(&args, "0")?, hooks),
        "bwrapProfile" => return compile_profile(js, &args, hooks, true),
        "seatbeltProfile" => return compile_profile(js, &args, hooks, false),
        "seatbeltAccepted" => return seatbelt_effects::accepted(js, js.get(&args, "0")?, &hooks),
        "seatbeltProbe" => json!(seatbelt::probe()),
        "seatbeltProgram" => return Ok(js.string(seatbelt::PROGRAM)),
        "seatbeltDenialSignatures" => json!(seatbelt::DENIAL_SIGNATURES),
        "seatbeltFailureRules" => seatbelt_effects::failure_rules(false),
        "seatbeltValidatedRules" => seatbelt_effects::failure_rules(true),
        "bwrapProbe" => {
            let root = js.get(&args, "0")?;
            let variant = text(js, &args, "1")?;
            let mut args = bwrap::base_args(&variant, "allow-all")
                .iter()
                .map(|arg| js.string(arg))
                .collect::<Vec<_>>();
            args.extend([js.string("--chdir"), root, js.string("--"), js.string("true")]);
            return freeze(js, js.array(&args)?);
        }
        "networkEnforcement" => return Ok(js.string(profile::network_enforcement(&text(js, &args, "0")?))),
        "bwrapProgram" => return Ok(js.string(bwrap::PROGRAM)),
        "bwrapDenialSignatures" => json!(bwrap::DENIAL_SIGNATURES),
        "bwrapFailureRules" => json!([{
            "fatalSignatures": ["bwrap:"],
            "excludedSignatures": ["execvp"],
            "informationalLines": ["bwrap: setting up uid map: Permission denied"],
        }]),
        _ => {
            return surface::dispatch(js, method, &args, hooks)
                .unwrap_or_else(|| Err(js.error("TypeError", "Unknown sandbox-node JavaScript operation")));
        }
    };
    freeze_json(js, &value)
}

fn text<J: Js>(js: J, object: &J::Value, key: &str) -> JsResult<J, String> {
    Ok(js.text(&js.get(object, key)?).unwrap_or_default())
}

fn compile_profile<J: Js>(js: J, args: &J::Value, hooks: J::Value, bubblewrap: bool) -> JsResult<J> {
    let prepare = || {
        let input = profile_input(js, args, &hooks, if bubblewrap { "3" } else { "2" })?;
        let variant = if bubblewrap {
            text(js, args, "2")?
        } else {
            String::new()
        };
        let sync = SyncEffects::from_dispatch(
            |_, _| Err("No synchronous sandbox profile effect".into()),
            |_| Err("No randomness for a sandbox profile".into()),
        );
        let task = BridgeTask::new(sync, |host, signal| async move {
            let result = if bubblewrap {
                bwrap::profile(&host, &signal, input, &variant).await
            } else {
                seatbelt::profile(&host, &signal, input).await
            };
            result.map(|args| json!(args)).map_err(callback_error)
        })
        .with_js_utf16(true);
        run_profile_task(js, task, hooks)
    };
    // The original async entry rejects even if a policy getter or callback throws synchronously.
    prepare().or_else(|error| js.call(&js.global_value("Promise")?, "reject", &[js.caught(error)?]))
}

fn run_profile_task<J: Js>(js: J, task: BridgeTask, hooks: J::Value) -> JsResult<J> {
    let call = js.function(move |[name, path, _]| profile_effect(js, &hooks, name, path))?;
    let host = js.record(&[("call", call)])?;
    let decode = js.function(move |[value, _, _]| freeze(js, value))?;
    let rehydrate = js.function(move |[error, _, _]| js.new_instance("Error", &[js.get(&error, "message")?]))?;
    let options = js.record(&[
        ("opaqueErrors", js.boolean(true)),
        ("decodeResult", decode),
        ("rehydrateUnhandledError", rehydrate),
    ])?;
    let args = js.array(&[task_handle(js, task)?, host, options, js.undefined()])?;
    run_task(js, args)
}

fn profile_input<J: Js>(js: J, args: &J::Value, hooks: &J::Value, aliases: &str) -> JsResult<J, profile::Profile> {
    let policy = js.get(args, "0")?;
    let network = js.get(&policy, "network")?;
    let network = if js.nullish(&network) {
        js.string("allow-all")
    } else {
        network
    };
    let layers = js.call(hooks, "grantLayers", &[policy.clone(), js.get(args, "1")?])?;
    let baseline = js.get(&policy, "baseline")?;
    let facts = js.record(&[
        ("workspaceRoot", js.get(&policy, "workspaceRoot")?),
        ("network", network),
        (
            "baseline",
            if js.nullish(&baseline) {
                js.string("read")
            } else {
                baseline
            },
        ),
        ("layers", layers),
        ("aliases", js.get(args, aliases)?),
    ])?;
    let encoded = js.text(&js.stringify(facts)?).unwrap_or_default();
    serde_json::from_str(&js_json_utf16::encode(&encoded)).map_err(|error| js.error("TypeError", &error.to_string()))
}

fn task_handle<J: Js>(js: J, task: BridgeTask) -> JsResult<J> {
    let task = Rc::new(RefCell::new(Some(task)));
    let state = Rc::clone(&task);
    let poll = js.function(move |_| {
        let mut task = state.borrow_mut();
        let task = task
            .as_mut()
            .ok_or_else(|| js.error("Error", "Sandbox profile task has closed"))?;
        let step = task
            .poll_json()
            .map_err(|error| js.error("Error", &error.to_string()))?;
        Ok(js.string(&step))
    })?;
    let free = {
        let state = Rc::clone(&task);
        js.function(move |_| {
            state.take();
            Ok(js.undefined())
        })?
    };
    let complete = effect_reply(js, Rc::clone(&task), BridgeTask::complete_json_text)?;
    let fail = effect_reply(js, task, BridgeTask::fail_json)?;
    js.record(&[
        ("poll", poll),
        ("free", free),
        ("completeJson", complete),
        ("fail", fail),
    ])
}

fn effect_reply<J: Js>(
    js: J,
    state: Rc<RefCell<Option<BridgeTask>>>,
    reply: fn(&BridgeTask, u32, &str) -> serde_json::Result<()>,
) -> JsResult<J> {
    js.function(move |[id, json, _]| {
        let id = js
            .numeric(&id)
            .unwrap_or_default()
            .to_string()
            .parse()
            .map_err(|_| js.error("TypeError", "Invalid sandbox profile effect ID"))?;
        let json = js.text(&json).unwrap_or_default();
        if let Some(task) = state.borrow().as_ref() {
            reply(task, id, &json).map_err(|error| js.error("Error", &error.to_string()))?;
        }
        Ok(js.undefined())
    })
}

fn profile_effect<J: Js>(js: J, hooks: &J::Value, name: J::Value, path: J::Value) -> JsResult<J> {
    let name = js.text(&name).unwrap_or_default();
    let effect = name
        .strip_prefix("sandbox.profile.")
        .ok_or_else(|| js.error("Error", "Unknown sandbox profile effect"))?;
    if matches!(effect, "lstat" | "join") {
        return alias_effects::dispatch(js, hooks, effect, path);
    }
    let value = js.call(hooks, effect, &[path]);
    if effect == "isReadableDirectory" {
        return promise(js, |scope| async move {
            Ok(js.boolean(scope.wait_result(value).await.is_ok()))
        });
    }
    value
}

fn freeze_json<J: Js>(js: J, value: &Value) -> JsResult<J> {
    freeze(js, js.parse(js.string(&value.to_string()))?)
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.type_of(&value) == super::Type::Object {
        let object = js.global_value("Object")?;
        for child in js.elements(&js.call(&object, "values", from_ref(&value))?)? {
            freeze(js, child)?;
        }
        js.call(&object, "freeze", from_ref(&value))?;
    }
    Ok(value)
}
