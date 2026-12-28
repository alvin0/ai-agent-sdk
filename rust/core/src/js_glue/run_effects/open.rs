//! The turn snapshot is captured eagerly. Only the first pull can acquire
//! live capabilities. No user references escape to the portable grant graph.
use super::{Js, JsResult, Type};
use crate::js_glue::tool_flow::spill::with_reader;
mod bind;

mod prepare;
struct Hooks<V> {
    callbacks: V,
    identity: V,
}
struct Catalog<V> {
    source: V,
    table: V,
    pinned: V,
    catalog: V,
}
struct Request<V> {
    system: V,
    forced: V,
    schemas: V,
    all: V,
    request: V,
}
struct Features<V> {
    programs: V,
    lifecycle: V,
    parent: V,
}
struct Open<J: Js> {
    js: J,
    ports: J::Value,
    options: J::Value,
    plan: J::Value,
    execution: J::Value,
    resources: J::Value,
}
impl<J: Js> Open<J> {
    fn option(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.options, key)
    }
    fn plan(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.plan, key)
    }
    fn flag(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.execution, key)
    }
    fn call(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.ports, key, args)
    }
    fn save(&self, key: &'static str, value: J::Value) -> JsResult<J> {
        self.js.set_static(&self.resources, key, &value)?;
        Ok(value)
    }
    fn history_binding(&self, programs: bool) -> JsResult<J> {
        let js = self.js;
        let runtime = self.call("getRustRuntime", &[])?;
        let engine = js.opt_get_static(&runtime, "AgentSessionEngine")?;
        let history = js.opt_get_static(&runtime, "RunHistoryHandle")?;
        let prototype = js.opt_get_static(&engine, "prototype")?;
        let owner = self.option("history")?;
        if !js.is_undefined(&history)
            && js.type_of(&js.opt_get_static(&prototype, "startTurn")?) == Type::Function
            && (!programs || js.type_of(&js.get_static(&prototype, "startProgramChild")?) == Type::Function)
            && js.is_instance(&owner, &js.get_static(&self.ports, "History")?)?
        {
            let handle = self.call("sharedRunHistory", &[owner, history])?;
            if js.truthy(&handle) {
                self.save("history", handle)?;
                return Ok(engine);
            }
        }
        Err(js.error("TypeError", &js.text(&self.flag("invalid")?).unwrap_or_default()))
    }
    fn acquire(&self, pinned: J::Value) -> JsResult<J> {
        let js = self.js;
        let programs = self.plan("programs")?;
        let engine_type = self.history_binding(!js.is_undefined(&programs))?;
        self.save("inline", self.flag("inline")?)?;
        let (hooks, has_snapshot) = self.snapshot_hooks()?;
        let catalog = self.catalog(pinned)?;
        let inline = js.truthy(&self.flag("inline")?);
        let lifecycle = if inline && !js.is_undefined(&self.option("lifecycleHooks")?) {
            self.call("captureLifecycle", &[self.option("lifecycleHooks")?])?
        } else {
            js.undefined()
        };
        self.save("lifecycle", lifecycle.clone())?;
        let trace = self.option("trace")?;
        let identity = self.save(
            "identity",
            js.record_static(&[("conversationId", js.opt_get_static(&trace, "conversationId")?)])?,
        )?;
        let tools = if inline {
            with_reader(js, &self.ports, catalog.catalog.clone(), self.option("spillStore")?)?
        } else {
            catalog.catalog.clone()
        };
        let controller = self.save("controller", js.new_instance("AbortController", &[])?)?;
        let parent = self.option("signal")?;
        let scope = self.save("scope", self.call("runAbortScope", &[controller, parent.clone()])?)?;

        let prepared = self.request(&tools, &scope)?;
        self.configure(&tools, has_snapshot, &lifecycle)?;
        let engine = self.save("engine", js.construct(&engine_type, &[])?)?;
        crate::js_glue::caller_store::session(
            js,
            &engine,
            &js.get_static(&self.resources, "history")?,
            js.undefined(),
        )?;
        let ids = self.ids()?;

        let catalog_host = self.bind_catalog(catalog, &programs, &prepared)?;
        let features = Features {
            programs,
            lifecycle,
            parent,
        };
        let Request {
            system,
            forced,
            schemas,
            request,
            ..
        } = prepared;
        let command = self.command(&ids, &catalog_host, features)?;
        self.trace(&command, inline, [system, forced, schemas])?;
        let slots = self.slots(
            &ids,
            &catalog_host,
            Hooks {
                callbacks: hooks,
                identity,
            },
        )?;
        self.connect(&ids, &command, (request, tools, slots))
    }
    fn snapshot_hooks(&self) -> JsResult<J, (J::Value, bool)> {
        let js = self.js;
        let owner = self.save("owner", self.option("history")?)?;
        let snapshot = self.call("callerHistorySnapshot", &[owner])?;
        let has_snapshot = !js.is_undefined(&snapshot);
        let hooks = self.option("hooks")?;
        let hooks = if has_snapshot {
            self.call("snapshotHooks", &[hooks, snapshot])?
        } else {
            hooks
        };
        Ok((hooks, has_snapshot))
    }
    fn connect(
        &self,
        ids: &J::Value,
        command: &J::Value,
        (request, tools, slots): (J::Value, J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let effects = self.save(
            "effects",
            self.call(
                "runEffects",
                &[
                    self.option("registry")?,
                    request,
                    tools,
                    js.opt_get_static(&self.option("accounting")?, "modelInvocation")?,
                    js.opt_get_static(&js.get_static(&self.resources, "ledger")?, "record")?,
                    slots,
                    js.get_static(ids, "firstModel")?,
                ],
            )?,
        )?;
        crate::js_glue::caller_store::errors(js, &js.get_static(&self.resources, "engine")?, &effects)?;
        js.set_static(command, "modelHost", &js.get_static(&effects, "modelHost")?)?;
        super::engine::channel(js, &self.resources, &self.ports, &self.options)
    }
}
/// Capture the options now. A failure waits for the first pull of the events.
pub(super) fn port<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let [input, purpose, host] = js.read_slots(args, ["1", "2", "3"])?;
    let capture = || {
        let turn = js.call_static(&host, "captureTurn", &[input, purpose])?;
        let [value, packet] = js.read_slots(&turn, ["value", "packet"])?;
        let tools = js.get_static(&value, "tools")?;
        let pinned = js.call_static(&host, "pinTurnCatalog", &[tools])?;
        js.array(&[js.string("openTurn"), packet, value, pinned, host.clone()])
    };
    match capture() {
        Ok(turn) => js.variadic(&turn, |js, turn, args| {
            let [emit, sink] = [0, 1].map(|index| args.get(index).cloned().unwrap_or_else(|| js.undefined()));
            js.extend(&js.get_static(&turn, "4")?, &[("emit", emit), ("sink", sink)])?;
            start(js, &turn)
        }),
        Err(error) => js.variadic(&js.caught(error)?, |js, error, _| Err(js.throw(error))),
    }
}

fn refuse<J: Js>(js: J, args: &J::Value, reason: J::Value) -> JsResult<J> {
    let packet = js.text(&js.get_static(args, "1")?).unwrap_or_default();
    let Some(start) = crate::tool::grant::snapshot::turn::refusal(&packet) else {
        return Err(js.throw(reason));
    };
    let ports = js.get_static(args, "4")?;
    let options = js.get_static(args, "2")?;
    let emit = js.get_static(&ports, "emit")?;
    js.call_static(
        &ports,
        "refuse",
        &[options, emit, reason, js.parse(js.string(&start.to_string()))?],
    )
}

pub(super) fn start<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let action = js.parse(js.string(&crate::tool::grant::host_admission(
        &js.text(&at("1")?).unwrap_or_default(),
    )))?;
    let error = js.get_static(&action, "error")?;
    if !js.is_undefined(&error) {
        let name = if js.equal(&js.get_static(&error, "name")?, &js.string("RangeError")) {
            "RangeError"
        } else {
            "TypeError"
        };
        let fault = js.error(name, &js.text(&js.get_static(&error, "message")?).unwrap_or_default());
        return refuse(js, args, js.caught(fault)?);
    }
    let plan = js.get_static(&js.get_static(&action, "args")?, "0")?;
    let operation = Open {
        js,
        ports: at("4")?,
        options: at("2")?,
        execution: js.get_static(&plan, "execution")?,
        plan,
        resources: js.object()?,
    };
    let result = operation.acquire(at("3")?);
    match result {
        Err(e) => {
            let reason = js.caught(e)?;
            // The parent cleanup region starts only once the scope exists.
            let resource = |key| js.get_static(&operation.resources, key);
            let scope = resource("scope")?;
            if !js.is_undefined(&scope) {
                js.call_static(&scope, "dispose", &[])?;
                let lifecycle = resource("lifecycle")?;
                if !js.nullish(&lifecycle) {
                    js.call_static(&lifecycle, "close", &[])?;
                }
                crate::js_glue::engine_handles::release(js, &resource("engine")?)?;
            }
            if js.truthy(&resource("refused")?) {
                return refuse(js, args, reason);
            }
            Err(js.throw(reason))
        }
        Ok(session) => {
            let stopped = if js.truthy(&operation.flag("inline")?) {
                "agent event consumer stopped"
            } else {
                "turn event consumer stopped"
            };
            operation.save("stopped", js.string(stopped))?;
            let release = js.entry("turn.release", |js, [engine, _, _]| {
                crate::js_glue::engine_handles::release(js, &engine)?;
                Ok(js.undefined())
            })?;
            operation.call("deliver", &[operation.resources.clone(), session, release])
        }
    }
}
