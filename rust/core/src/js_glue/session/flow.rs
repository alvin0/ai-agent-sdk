//! Session operations. All live values retained between transitions belong to
//! JS objects bound to the callback, never to a Rust closure or global.
use crate::js_glue::{Js, JsResult};

struct Operation<'a, V> {
    op: &'a str,
    config: &'a V,
    instructions: &'a V,
}
#[derive(Clone)]
struct Flow<J: Js> {
    js: J,
    host: J::Value,
    runtime: J::Value,
}

type Transition<J> = fn(&Flow<J>, &<J as Js>::Value, &[<J as Js>::Value]) -> JsResult<J>;

mod admission;
mod callbacks;
mod carriers;
mod catalog;
mod compaction;
pub(in crate::js_glue) mod failure;
mod join;
mod linked;
mod member;
mod program_catalog;
mod share;
mod skills;
mod storage;
pub(in crate::js_glue) use storage::refused_entry;

pub(in crate::js_glue) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    js.variadic(&js.get_static(args, "0")?, |js, host, args| {
        let [runtime, method, owner, rest @ ..] = args else {
            return Err(js.error("TypeError", "Missing session arguments"));
        };
        let flow = Flow {
            js,
            host,
            runtime: runtime.clone(),
        };
        invoke(flow, js.text(method).unwrap_or_default(), owner.clone(), rest)
    })
}
fn invoke<J: Js>(flow: Flow<J>, method: String, owner: J::Value, args: &[J::Value]) -> JsResult<J> {
    let js = flow.js;
    let arg = |i: usize| args.get(i).cloned().unwrap_or_else(|| js.undefined());
    let a = arg(0);
    let b = arg(1);
    match method.as_str() {
        "terminal" => failure::terminal(js, owner),
        "publicationError" => failure::error(js, &flow.host, [&owner, &a, &b]),
        "reportCause" => failure::reported(js, &flow.host, owner, a),
        "interrupted" => failure::interrupted(js, &flow.host, [owner, a, b]),
        "reachHistory" => flow.reach_history(&owner).map(|()| js.undefined()),
        "releaseHandle" => release_handle(js, owner, a),
        "mirrorHistory" => flow.history(&owner, &a, &b),
        "mirrorMemory" => flow.memory(&owner, &a, &b),
        "callerStores" => {
            crate::js_glue::caller_store::session(js, &owner, &a, b)?;
            Ok(js.undefined())
        }
        "forced" => super::without_tools(js, &owner),
        "spillReader" => crate::js_glue::tool_flow::spill::with_reader(js, &flow.host, owner, a),
        "member" => flow.member(owner, args),
        "linkedMemory" => flow.linked_memory(owner),
        "instructionPlan" => instructions(js, &owner),
        "synthesis" => flow.synthesis(owner, a, b),
        "teamAttach" => crate::js_glue::engine_handles::attach(js, &owner, &a).map(|()| js.undefined()),
        "teamDispose" => crate::js_glue::engine_handles::dispose(js, &owner).map(|()| js.undefined()),
        "teamFree" => crate::js_glue::engine_handles::free_team(js, &owner).map(|()| js.undefined()),
        "teamCatalog" => flow.team_catalog(owner, a),
        "compaction" => flow.compaction(&owner, &flow.profile(&owner)?),
        "system" => flow.system(
            &owner,
            &flow.profile(&owner)?,
            (a, js.is_undefined(&b) || js.truthy(&b)),
        ),
        "inherit" => inherited_tools(js, &flow.host, &owner),
        "stores" => flow.stores(&owner, a, b),
        "history" | "memory" | "unanswered" | "inject" => flow.storage(&method, owner, a),
        "compact" | "runtimeCompact" => flow.compact(owner, a, (b, method == "compact")),
        "bindCallbacks" => flow.bind_callbacks(&owner, &a),
        "captureSources" => flow.capture_sources(&owner, &a).map(|()| js.undefined()),
        _ => Err(js.error("TypeError", "Unknown session operation")),
    }
}

impl<J: Js> Flow<J> {
    fn bind(&self, state: &J::Value, resume: Transition<J>) -> JsResult<J> {
        self.js.bind_shared_slots(
            ("session.flow", resume as usize),
            (&self.host, &[self.runtime.clone(), state.clone()]),
            move |js, host, args| {
                let [runtime, state, rest @ ..] = args else {
                    return Err(js.error("TypeError", "Missing session callback state"));
                };
                resume(
                    &Self {
                        js,
                        host,
                        runtime: runtime.clone(),
                    },
                    state,
                    rest,
                )
            },
        )
    }
    fn h(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        js.invoke(&js.get_static(&self.host, name)?, &js.undefined(), args)
    }
    fn map(&self, name: &'static str, op: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.js.get_static(&self.host, name)?, op, args)
    }
    fn state(&self, owner: &J::Value) -> JsResult<J> {
        self.map("states", "get", std::slice::from_ref(owner))
    }
    fn profile(&self, owner: &J::Value) -> JsResult<J> {
        self.h("sessionProfile", std::slice::from_ref(owner))
    }
    fn flag(&self, v: &J::Value, key: &'static str) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.opt_get_static(v, key)?))
    }
    fn is(&self, v: &J::Value, key: &'static str, text: &str) -> JsResult<J, bool> {
        Ok(self.js.equal(&self.js.get_static(v, key)?, &self.js.string(text)))
    }
    fn diagnostic(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.h("sessionDiagnostics", &[])?, key)
    }
    fn fail(&self, key: &'static str) -> JsResult<J> {
        Err(self.js.throw(self.h("hostError", &[self.diagnostic(key)?])?))
    }
    // The profile of a session is fixed while one synchronous step runs.
    // Resolve it once per step and pass it on.
    fn broker(&self, owner: &J::Value, profile: &J::Value) -> JsResult<J> {
        let js = self.js;
        if self.flag(profile, "broker")? {
            js.get_static(&js.get_static(owner, "options")?, "userInput")
        } else {
            Ok(js.undefined())
        }
    }
    fn compaction(&self, owner: &J::Value, profile: &J::Value) -> JsResult<J> {
        let js = self.js;
        match js.text(&js.get_static(profile, "compaction")?).as_deref() {
            Some("definition") => js.get_static(&js.get_static(owner, "definition")?, "compaction"),
            Some("session") => self.h(
                "resolveCompactionConfig",
                &[js.get_static(&js.get_static(owner, "options")?, "compaction")?],
            ),
            _ => Ok(js.boolean(false)),
        }
    }
    fn system(&self, owner: &J::Value, profile: &J::Value, (instructions, skills): (J::Value, bool)) -> JsResult<J> {
        let js = self.js;
        let source = if skills {
            js.get_static(&js.get_static(profile, "system")?, "source")?
        } else {
            js.get_static(profile, "restrictedSource")?
        };
        self.h("renderSession", &[owner.clone(), profile.clone(), instructions, source])
    }
}

fn instructions<J: Js>(js: J, mask: &J::Value) -> JsResult<J> {
    use crate::run_engine::host_plan::{instruction_base, instruction_sections};
    let bits = crate::js_glue::descriptor_graph::word(js.numeric(mask));
    let base = instruction_base([bits & 1 != 0]);
    let sections = instruction_sections([bits & 2 != 0, bits & 4 != 0]);
    js.record_static(&[("base", js.string(base)), ("sections", js.string(sections))])
}

pub(super) fn inherited_tools<J: Js>(js: J, host: &J::Value, state: &J::Value) -> JsResult<J> {
    if js.is_undefined(state) {
        let diagnostics = js.call_static(host, "sessionDiagnostics", &[])?;
        return Err(js.throw(js.call_static(host, "hostError", &[js.get_static(&diagnostics, "lead")?])?));
    }
    js.get_static(state, "tools")
}

// WASM child handles may still borrow a closed engine. Return the lead and engine together.
fn release_handle<J: Js>(js: J, state: J::Value, closing: J::Value) -> JsResult<J> {
    use crate::js_glue::engine_handles;
    let engine = js.get_static(&state, "engine")?;
    if js.truthy(&closing) {
        let pair = js.object()?;
        engine_handles::mark_close(js, &pair)?;
        engine_handles::end_lead(js, &engine, &pair)?;
    }
    engine_handles::release(js, &engine)?;
    Ok(js.undefined())
}
