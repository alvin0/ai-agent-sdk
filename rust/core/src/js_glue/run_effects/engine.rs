//! Live run driver. JS owns references to the run and to in-flight operations.
//! Bound functions retain their receiver through JS so cycles stay traceable.
//! No callback captures a native strong reference to the state it serves.
use super::{Js, JsResult, TEARDOWN_MS};
use crate::run_engine::host_plan::{EffectProfile, effect_entry, model_entry};
use std::cell::OnceCell;
// Private callbacks with up to two arguments share one carrier function
// per method. Only the JS bind retains this run, so abandoned cycles stay
// collectable. Wider callbacks still use function5.
macro_rules! bind_pair {
    ($run:expr, $method:ident) => {{
        let run = &$run;
        let js = run.js;
        let entry = js.entry(concat!("run.", stringify!($method)), |js, [state, a, b]| {
            let run = Run::new(js, state);
            run.$method([a, b, js.undefined(), js.undefined()])
        })?;
        js.bind_private(&entry, &[js.undefined(), run.state.clone()])
    }};
}

mod around;
mod batch;
mod catalog;
mod config;
mod cursor;
mod dispatch;
mod effects;
mod followup;
mod input;
mod issue;
mod launch;
mod lifetime;
mod linger;
mod logger;
pub(in crate::js_glue) use logger::root_correlation;
mod memory;
mod methods;
mod model;
mod ports;
mod program;
mod publication;
mod sources;
mod termination;
mod tools;
mod transport;
mod turn;
mod turn_catalog;
pub(super) fn turn_catalog<J: Js>(js: J, state: J::Value) -> JsResult<J> {
    Run::new(js, state).catalog_host()
}
pub(super) use turn::channel;

type Args<J> = [<J as Js>::Value; 4];
type Method<J> = fn(&Run<J>, Args<J>) -> JsResult<J>;
struct Run<J: Js> {
    js: J,
    state: J::Value,
    fixed: [OnceCell<J::Value>; 3],
}

impl<J: Js> Run<J> {
    fn new(js: J, state: J::Value) -> Self {
        Self {
            js,
            state,
            fixed: std::array::from_fn(|_| OnceCell::new()),
        }
    }
    // These private slots are set once, before the first read. Hold them for
    // this activation only. Drop the run before any wait.
    fn parent(&self, key: &'static str) -> JsResult<J> {
        let index = match key {
            "host" => 0,
            "direct" => 1,
            "port" => 2,
            _ => return self.get(key),
        };
        let slot = self.fixed.get(index);
        if let Some(value) = slot.and_then(OnceCell::get) {
            return Ok(value.clone());
        }
        let value = self.get(key)?;
        if let Some(slot) = slot {
            let _ = slot.set(value.clone());
        }
        Ok(value)
    }
    // The caller may instrument these globals after the carriers load.
    fn live_method(&self, owner: &'static str, key: &'static str) -> JsResult<J, impl FnOnce(J::Value) -> JsResult<J>> {
        let j = self.js;
        let receiver = j.get_static(&j.global()?, owner)?;
        let method = j.get_static(&receiver, key)?;
        Ok(move |value| j.invoke(&method, &receiver, &[value]))
    }
    fn get(&self, key: &'static str) -> JsResult<J> {
        let [value] = self.js.read_slots(&self.state, [key])?;
        Ok(value)
    }
    fn put(&self, key: &'static str, value: &J::Value) -> JsResult<J, ()> {
        self.js.write_slot(&self.state, key, value)
    }
    fn take(&self, key: &'static str) -> JsResult<J> {
        let v = self.get(key)?;
        self.put(key, &self.js.undefined())?;
        Ok(v)
    }
    fn field(&self, parent: &'static str, key: &'static str) -> JsResult<J> {
        let [value] = self.js.read_slots(&self.parent(parent)?, [key])?;
        Ok(value)
    }
    fn opt(&self, parent: &'static str, key: &'static str) -> JsResult<J> {
        self.js.opt_get_static(&self.parent(parent)?, key)
    }
    fn direct(&self, key: &'static str) -> JsResult<J> {
        self.opt("direct", key)
    }
    fn host(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        let j = self.js;
        j.invoke(&self.field("host", key)?, &j.undefined(), args)
    }
    fn lease(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        crate::js_glue::tool_flow::leases::dispatch(self.js, self.get("leases")?, key, args)
    }
    fn call(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.get(key)?, &self.js.undefined(), args)
    }
    fn child(&self, fields: &[(&'static str, J::Value)]) -> JsResult<J, Self> {
        let j = self.js;
        let state = j.call_static(&j.global_value("Object")?, "create", std::slice::from_ref(&self.state))?;
        for (k, v) in fields {
            j.write_slot(&state, k, v)?;
        }
        Ok(Self::new(j, state))
    }
    fn bind(&self, method: Method<J>) -> JsResult<J> {
        let js = self.js;
        let build = || js.function5(move |[state, a, b, c, d]| method(&Self::new(js, state), [a, b, c, d]));
        let f = js.shared(("run.method", method as usize), build)?;
        js.bind_private(&f, &[js.undefined(), self.state.clone()])
    }
    fn copy(&self, source: J::Value, fields: &[(&'static str, J::Value)]) -> JsResult<J> {
        let j = self.js;
        let v = j.object()?;
        j.spread(&v, source)?;
        for (k, x) in fields {
            j.set_static(&v, k, x)?;
        }
        Ok(v)
    }
    fn resume(&self, result: J::Value, method: Method<J>) -> JsResult<J> {
        let j = self.js;
        if j.is_instance(&result, &j.global_value("Promise")?)? {
            j.call_static(&result, "then", &[self.bind(method)?])
        } else {
            method(self, [result, j.undefined(), j.undefined(), j.undefined()])
        }
    }
    fn option(&self, field: &'static str, default: J::Value) -> JsResult<J> {
        let x = self.direct(field)?;
        Ok(if self.js.nullish(&x) { default } else { x })
    }
    fn policies(&self) -> JsResult<J> {
        self.option("policies", self.js.array(&[])?)
    }
    fn teardown(&self) -> JsResult<J> {
        self.option("toolTeardownMs", self.js.number(TEARDOWN_MS))
    }
    /// The host opens the record of a run with all its slots.
    fn setup(&self) -> JsResult<J> {
        let j = self.js;
        let facts = self.host("runFacts", std::slice::from_ref(&self.state))?;
        let plan = effect_entry(crate::js_glue::descriptor_graph::word(j.numeric(&facts)));
        if !plan.signal {
            return Err(j.error("Error", "Run effects require a cancellation signal"));
        }
        self.setup_ports(&plan)?;
        self.effects(&plan)
    }
}
fn progress<J: Js>(j: J, p: &EffectProfile) -> J::Value {
    p.progress
        .map_or_else(|| j.boolean(false), |value| j.number(f64::from(value)))
}
fn route<J: Js>(j: J, [direct, adapter, transport]: [bool; 3], context: &J::Value) -> JsResult<J, u32> {
    let mut bits = u32::from(direct) | u32::from(adapter) << 1 | u32::from(transport) << 2;
    for (key, flag) in [("observation", 8), ("scope", 16)] {
        if model_entry(bits) & 2 == 0 {
            break;
        }
        if j.truthy(&j.opt_get_static(context, key)?) {
            bits |= flag
        }
    }
    Ok(model_entry(bits))
}
/// What can add tools or context to a turn after its start.
pub(in crate::js_glue) fn sources<J: Js>(
    j: J,
    [skills, runtime, programs]: [bool; 3],
    tools: &J::Value,
) -> JsResult<J> {
    if !(skills || runtime || programs) {
        return Ok(j.undefined());
    }
    let contexts = if programs && !runtime {
        let test = j.function(move |[tool, _, _]| {
            Ok(j.boolean(!j.is_undefined(&j.get_static(&tool, "experimentalProgramContext")?)))
        })?;
        j.call_static(tools, "some", &[test])?
    } else {
        j.boolean(false)
    };
    j.record_static(&[
        ("skills", j.boolean(skills)),
        ("runtime", j.boolean(runtime)),
        ("contexts", contexts),
    ])
}
pub(super) fn start<J: Js>(js: J, args: &J::Value, key: Option<&str>) -> JsResult<J> {
    if key == Some("cursor") {
        return cursor::open(js, false);
    }
    let state = js.get_static(args, "1")?;
    let run = Run::new(js, state);
    match key {
        Some(op @ ("injectTurn" | "hasTurnInput" | "snapshotTurnInput")) => run.followup(op),
        Some("sessionConfig") => run.session_config(),
        Some("endLifecycle") => run.end_lifecycle(),
        Some("publication") => run.next_publication(),
        Some("issue") => run.issue_capability(),
        Some("releaseEffects") => run.release_effects(),
        Some("pinTurn") => run.pin_turn(),
        Some("modelInput") => run.model_input(),
        Some("requestLimit") => run.measure_request(&run.get("base")?),
        Some("programWidths") => run.program_widths(),
        Some("linkedMemory") => run.linked_memory(),
        _ => run.setup(),
    }
}
