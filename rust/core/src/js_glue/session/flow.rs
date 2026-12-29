//! Session operations. All live values retained between transitions belong to
//! JS objects bound to the callback, never to a Rust closure or global.
use crate::js_glue::{Js, JsResult, Type};

struct Launch<V> {
    invocation: V,
    run: bool,
    silent: bool,
    instructions: V,
    config: V,
}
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
mod catalog;
mod command;
mod drive;
mod entry;
pub(in crate::js_glue) mod failure;
mod finish;
mod join;
mod launch;
mod linked;
mod member;
mod opening;
mod profiles;
mod program_catalog;
mod projection;
mod share;
mod skills;
mod storage;
pub(in crate::js_glue) use storage::refused_entry;
mod stream;
mod tools;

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
        "finishDrive" => flow.finish_drive(owner, args),
        "inputs" | "memberSnapshot" | "retain" | "invocation" => flow.entry(&method, owner, args),
        "reachHistory" => flow.reach_history(&owner).map(|()| js.undefined()),
        "releaseHandle" => release_handle(js, owner, a),
        "profileFacts" => flow.profile_facts(&owner, &a),
        "profile" => flow.resolve_profile(&owner),
        "member" => flow.member(owner, args),
        "linkedMemory" => flow.linked_memory(owner),
        "instructions" => flow.instructions(&owner, a),
        "synthesis" => flow.synthesis(owner, a, b),
        "teamPorts" => super::managed::ports::ports(js, flow.host, owner),
        "teamCatalog" => flow.team_catalog(owner, a),
        "broker" => flow.broker(&owner, &flow.profile(&owner)?),
        "compaction" => flow.compaction(&owner, &flow.profile(&owner)?),
        "maintenance" => flow.maintenance(&owner),
        "system" => flow.system(
            &owner,
            &flow.profile(&owner)?,
            (a, js.is_undefined(&b) || js.truthy(&b)),
        ),
        "skills" => flow.skills(&owner, &a),
        "select" => flow.select(a, &owner),
        "hooks" => js.opt_get_static(&flow.state(&owner)?, "lifecycle"),
        "inherit" => inherited_tools(js, &flow.host, &owner),
        "surface" => flow.surface_packet(&owner, (&a, b)),
        "stores" => flow.stores(&owner, a, b),
        "capture" => flow.capture(&owner, a),
        "attach" => flow.attach(&owner, a),
        "restore" => flow.restore(owner, a, b),
        "expose" => flow.expose(owner, a, (b, arg(2))),
        "history" | "memory" | "unanswered" | "inject" => flow.storage(&method, owner, a),
        "compact" | "runtimeCompact" => flow.compact(owner, a, (b, method == "compact")),
        "runtimeStream" if js.is_undefined(&js.get_static(&owner, "definition")?) => Ok(js.undefined()),
        "runtimeStream" | "stream" | "run" => flow.launch(
            owner,
            a,
            Launch {
                silent: method == "runtimeStream" && flow.flag(&b, "silentRuntimeRun")?,
                invocation: b,
                run: method == "run",
                instructions: arg(if method == "runtimeStream" { 3 } else { 2 }),
                config: arg(if method == "runtimeStream" { 2 } else { 3 }),
            },
        ),
        _ => Err(js.error("TypeError", "Unknown session operation")),
    }
}

impl<J: Js> Flow<J> {
    fn surface_packet(&self, owner: &J::Value, args: (&J::Value, J::Value)) -> JsResult<J> {
        let [schemas, count, model] = self.surface(owner, &self.profile(owner)?, args)?;
        self.js.record_static(&[
            ("schemas", schemas),
            ("staticSchemaCount", count),
            ("modelTools", model),
        ])
    }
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
        let find = self.js.get_static(&self.host, "installedProfile")?;
        if self.js.is_undefined(&find) {
            self.h("sessionProfile", std::slice::from_ref(owner))
        } else {
            self.installed_profile(owner, &find)
        }
    }
    fn field(&self, owner: &J::Value, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.profile(owner)?, key)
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
    fn maintenance(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let profile = self.profile(owner)?;
        if self.is(&profile, "compaction", "disabled")? {
            return Ok(js.undefined());
        }
        let policy = self.compaction(owner, &profile)?;
        js.record_static(&[
            ("auto", js.boolean(js.truthy(&js.get_static(&policy, "auto")?))),
            ("pressureRetries", js.get_static(&policy, "compactionRetries")?),
            ("overflowRetries", js.get_static(&policy, "maxOverflowRetries")?),
        ])
    }
    fn system(&self, owner: &J::Value, profile: &J::Value, (instructions, skills): (J::Value, bool)) -> JsResult<J> {
        let js = self.js;
        let source = if skills {
            js.get_static(&js.get_static(profile, "system")?, "source")?
        } else {
            js.get_static(profile, "restrictedSource")?
        };
        self.render(owner, profile, (instructions, &source))
    }
    fn render(
        &self,
        owner: &J::Value,
        profile: &J::Value,
        (instructions, source): (J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let definition = js.get_static(owner, "definition")?;
        let owned = js.equal(source, &js.string("owner"));
        let base = if owned {
            js.call_static(owner, "systemInstructions", std::slice::from_ref(&instructions))?
        } else {
            let skills = if js.equal(source, &js.string("managed")) {
                js.get_static(owner, "skills")?
            } else {
                js.undefined()
            };
            self.h(
                "sessionSystemInstructions",
                &[js.record_static(&[
                    ("definition", definition.clone()),
                    ("skills", skills),
                    ("team", js.undefined()),
                ])?],
            )?
        };
        let commentary = js.get_static(&definition, "commentary")?;
        let policy = js.call_static(
            &self.runtime,
            "composeSessionSystem",
            &[
                js.string(""),
                js.get_static(profile, "mode")?,
                if js.type_of(&commentary) == Type::String {
                    commentary
                } else {
                    js.string("")
                },
                js.undefined(),
            ],
        )?;
        // Join the text of the application here. A binding argument is UTF-8, it
        // would replace a character that ends in the middle.
        let gap = js.string("\n\n");
        let head = if owned || js.nullish(&instructions) {
            base
        } else {
            js.call_static(&base, "concat", &[gap.clone(), instructions])?
        };
        let empty = js.string("");
        if js.equal(&policy, &empty) {
            return Ok(head);
        }
        if js.equal(&head, &empty) {
            return Ok(policy);
        }
        js.call_static(&head, "concat", &[gap, policy])
    }
}

impl<J: Js> Flow<J> {
    fn instructions(&self, input: &J::Value, extra: J::Value) -> JsResult<J> {
        use crate::run_engine::host_plan::{instruction_base, instruction_sections};
        let js = self.js;
        let definition = js.get_static(input, "definition")?;
        let skills = js.get_static(input, "skills")?;
        let team = js.get_static(input, "team")?;
        let mut base = js.get_static(&definition, "instructions")?;
        if instruction_base([!js.is_undefined(&skills)]) == "render" {
            base = self.h(
                "renderSkillCatalog",
                &[
                    base,
                    js.call_static(&skills, "summaries", &[])?,
                    js.get_static(&definition, "skillOptions")?,
                ],
            )?;
        }
        match instruction_sections([!js.is_undefined(&team), !js.is_undefined(&extra)]) {
            "team" => {
                let target = js.get_static(&team, "team")?;
                let read = js.get_static(&target, "instructionsFor")?;
                let mut name = js.get_static(&team, "name")?;
                if js.nullish(&name) {
                    name = js.get_static(&definition, "id")?;
                }
                // int32y agent-session-system-instructions.ts:24
                let value = js
                    .invoke(&read, &target, &[name])
                    .or_else(|e| js.member_failure(&read, "team.team.instructionsFor", e))?;
                let text = self.h("interpolate", &[value])?;
                self.h(
                    "agentPolicy",
                    &[js.string("composeInstructions"), js.array(&[base, text, extra])?],
                )
            }
            "overlay" => self.h(
                "agentPolicy",
                &[js.string("appendInstructions"), js.array(&[base, extra])?],
            ),
            _ => Ok(base),
        }
    }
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
