//! Keep first appends in the session journal until a richer operation or
//! reentrant callback requires materialization. The bound method owns all JS
//! references so that a journal and its owner can be collected together.
use super::{Js, JsResult, bind_methods};
use crate::js_glue::Type;

struct Initial<J: Js> {
    js: J,
    api: J::Value,
    state: J::Value,
}

pub(super) fn open<J: Js>(js: J, api: J::Value) -> JsResult<J> {
    let seq = js.get_static(&js.get_static(&api, "admission")?, "first")?;
    let state = js.record_static(&[
        ("seq", seq),
        ("bytes", js.number(0.)),
        ("current", js.undefined()),
        ("journal", js.undefined()),
        ("reading", js.boolean(false)),
        ("transfer", js.object()?),
        ("rows", js.array(&[])?),
        ("nodes", js.array(&[])?),
        ("cached", js.undefined()),
    ])?;
    bind_methods(
        js,
        (&api, &state),
        &[
            "append",
            "appendBatch",
            "entries",
            "generation",
            "imageRetentionPolicy",
            "imageRetentionSnapshot",
            "messages",
            "surface",
            "snapshot",
            "configureImageRetention",
            "recordImageRetention",
            "hydrate",
        ],
        move |api, state, name, args| Initial { js, api, state }.method(name, args),
    )
}

impl<J: Js> Initial<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_object_static(&self.state, key)
    }
    fn set(&self, key: &'static str, value: &J::Value) -> JsResult<J, ()> {
        self.js.set_static(&self.state, key, value)
    }
    fn hook(&self, key: &'static str) -> JsResult<J> {
        self.js.get_object_static(&self.api, key)
    }
    fn invoke(&self, key: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.invoke(&self.hook(key)?, &self.js.undefined(), args)
    }
    fn method(&self, key: &'static str, [first, second]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        let current = self.get("current")?;
        match key {
            "append" => {
                let op = if js.is_undefined(&second) {
                    js.get_static(&self.hook("admission")?, "surface")?
                } else {
                    second
                };
                if js.truthy(&self.get("reading")?)
                    || js.truthy(&current)
                    || !js.truthy(&self.invoke("usesNativeHistoryClone", &[])?)
                    || !js.truthy(&js.global_value("structuredClone")?)
                    || !js.equal(
                        &js.get_static(&js.global_value("Object")?, "freeze")?,
                        &js.get_static(&self.hook("historyJournalHooks")?, "freezeEntries")?,
                    )
                {
                    return js.call_static(&self.materialize()?, "append", &[first, op]);
                }
                self.set("reading", &js.boolean(true))?;
                let result = self.capture(first, op);
                self.set("reading", &js.boolean(false))?;
                result
            }
            "entries" if !js.truthy(&current) => self.snapshot(),
            "generation" => {
                let value = js.opt_call(&current, key, &[])?;
                if js.nullish(&value) {
                    js.get_static(&self.hook("admission")?, "generation")
                } else {
                    Ok(value)
                }
            }
            "imageRetentionPolicy" | "imageRetentionSnapshot" if js.nullish(&current) => Ok(js.undefined()),
            "entries" | "messages" | "surface" | "snapshot" | "imageRetentionPolicy" | "imageRetentionSnapshot" => {
                js.call_static(&self.materialize()?, key, &[])
            }
            _ => js.call_static(&self.materialize()?, key, &[first]),
        }
    }
    fn snapshot(&self) -> JsResult<J> {
        let js = self.js;
        let cached = self.get("cached")?;
        if js.truthy(&cached) {
            return Ok(cached);
        }
        let entries = self.invoke("snapshot", &[self.get("rows")?])?;
        if js.equal(
            &js.get_static(&js.global_value("Object")?, "freeze")?,
            &self.hook("freeze")?,
        ) {
            self.set("cached", &entries)?;
            let weak = js.get_static(&js.global()?, "WeakRef")?;
            if js.type_of(&weak) == Type::Function {
                let map = self.hook("published")?;
                let set = js.get_static(&map, "set")?;
                let reference = js.construct(&weak, &[self.get("nodes")?])?;
                js.invoke(&set, &map, &[entries.clone(), reference])?;
            }
        }
        Ok(entries)
    }
    fn materialize(&self) -> JsResult<J> {
        let js = self.js;
        let current = self.get("current")?;
        if js.truthy(&current) {
            return Ok(current);
        }
        let host = self.invoke("create", &[self.get("transfer")?])?;
        let rows = self.get("rows")?;
        if js.truthy(&js.get_static(&rows, "length")?) {
            let validation = self.invoke("validateEntries", std::slice::from_ref(&rows))?;
            let payload = js.record_static(&[
                ("entries", rows.clone()),
                ("bytes", self.get("bytes")?),
                ("validation", validation),
            ])?;
            js.call_static(&host, "hydrate", &[payload])?;
        }
        let prior = self.invoke("consumeInitialHistory", &[self.hook("owner")?])?;
        if !js.nullish(&prior) {
            js.opt_call(&js.get_static(&prior, "journal")?, "free", &[])?;
        }
        self.set("journal", &js.undefined())?;
        js.set_static(&self.get("nodes")?, "length", &js.number(0.0))?;
        js.set_static(&rows, "length", &js.number(0.0))?;
        self.set("cached", &js.undefined())?;
        self.set("current", &host)?;
        Ok(host)
    }
    fn clone_row(&self, source: J::Value) -> JsResult<J> {
        let js = self.js;
        let arg = std::slice::from_ref(&source);
        match js.global_call("structuredClone", arg) {
            Ok(row) => Ok(row),
            Err(error) => {
                let original = js.caught(error)?;
                match js.call_static(&js.global_value("JSON")?, "stringify", arg) {
                    Ok(packet) => self.invoke("captureFailure", &[js.boolean(!js.is_undefined(&packet)), original]),
                    Err(error) => self.invoke(
                        "captureFailure",
                        &[
                            js.boolean(false),
                            original,
                            js.record_static(&[("cause", js.caught(error)?)])?,
                        ],
                    ),
                }
            }
        }
    }
    fn capture(&self, event: J::Value, op: J::Value) -> JsResult<J> {
        let js = self.js;
        let source = js.record_static(&[("seq", self.get("seq")?), ("event", event), ("surfaceOp", op)])?;
        let captured = self.invoke("capturePlain", std::slice::from_ref(&source))?;
        let row = if js.nullish(&captured) {
            self.clone_row(source)?
        } else {
            js.get_static(&captured, "row")?
        };
        let packet = self.invoke("serializedHistory", std::slice::from_ref(&row))?;
        if !js.truthy(&self.get("current")?) {
            let graph = if js.nullish(&captured) {
                self.invoke("captureGraph", std::slice::from_ref(&row))?
            } else {
                captured
            };
            if self.admit(&packet, &graph)? {
                return self.publish(row, js.get_static(&graph, "objects")?);
            }
        }
        let host = self.materialize()?;
        let seed = js.array(&[row.clone(), self.invoke("historyByteLength", &[packet])?])?;
        js.set_static(&self.get("transfer")?, "seed", &seed)?;
        js.call_static(
            &host,
            "append",
            &[js.get_static(&row, "event")?, js.get_static(&row, "surfaceOp")?],
        )
    }
    fn publish(&self, row: J::Value, objects: J::Value) -> JsResult<J> {
        let js = self.js;
        self.set("cached", &js.undefined())?;
        js.call_static(&self.get("rows")?, "push", std::slice::from_ref(&row))?;
        self.invoke("freezeAll", &[objects])?;
        let object = js.get_static(&js.global()?, "Object")?;
        let own = js.get_static(&object, "hasOwn")?;
        let event = || js.get_static(&row, "event");
        if js.truthy(&js.invoke(&own, &object, &[event()?, js.string("message")])?) && js.has(&event()?, "message")? {
            let seq = js.get_static(&row, "seq")?;
            let message = js.get_static(&event()?, "message")?;
            let nodes = self.get("nodes")?;
            let push = js.get_static(&nodes, "push")?;
            let node = js.record_static(&[("seq", seq), ("message", message)])?;
            let frozen = js.call_static(&js.get_static(&js.global()?, "Object")?, "freeze", &[node])?;
            js.invoke(&push, &nodes, &[frozen])?;
        }
        Ok(row)
    }
    fn admit(&self, packet: &J::Value, graph: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let facts = js.get_static(graph, "facts")?;
        let arrays = js.get_static(graph, "arrays")?;
        let journal = self.get("journal")?;
        if js.truthy(&journal) {
            let json = js.global_value("JSON")?;
            let parse = js.get_static(&json, "parse")?;
            let receipt = js.call_static(&journal, "captureReceipt", &[packet.clone(), facts, arrays])?;
            let pair = js.invoke(&parse, &json, &[receipt])?;
            if !js.truthy(&pair) {
                return Ok(false);
            }
            self.set("seq", &js.get_static(&pair, "0")?)?;
            self.set("bytes", &js.get_static(&pair, "1")?)?;
        } else {
            let first = self.invoke("firstPacket", &[facts, arrays, packet.clone()])?;
            let handle = capture(self.js, &self.hook("Handle")?, first)?;
            self.set("journal", &handle)?;
            if !js.truthy(&handle) {
                return Ok(false);
            }
            self.set("seq", &js.get_static(&self.hook("admission")?, "afterFirst")?)?;
            self.set(
                "bytes",
                &self.invoke("historyByteLength", std::slice::from_ref(packet))?,
            )?;
            let rows = self.get("rows")?;
            let entry = js.record_static(&[("journal", handle), ("rows", rows)])?;
            js.call_static(&self.hook("admitted")?, "set", &[self.hook("owner")?, entry])?;
        }
        Ok(true)
    }
}

// WASM returns a nullable handle. N-API constructs the receiver in place
// and reports unsupported input separately from a thrown carrier failure.
pub(super) fn capture<J: Js>(js: J, constructor: &J::Value, packet: J::Value) -> JsResult<J> {
    if js.truthy(&js.get_static(constructor, "captureFirst")?) {
        return js.call_static(constructor, "captureFirst", &[packet]);
    }
    let object = js.get_static(&js.global()?, "Object")?;
    let receipt = js.call_static(&object, "create", &[js.null()])?;
    let handle = js.construct(constructor, &[packet, receipt.clone()])?;
    if js.truthy(&js.get_static(&receipt, "unsupported")?) {
        Ok(js.undefined())
    } else {
        Ok(handle)
    }
}

pub(super) fn admit<J: Js>(js: J, api: &J::Value) -> JsResult<J> {
    let limits = js.get_static(api, "limits")?;
    let slots = js.read_slots(&limits, ["maxEntries", "maxEntryBytes", "maxBytes"])?;
    let fields = js.call_static(&js.array(&slots)?, "map", &[js.get_static(api, "captureLimit")?])?;
    let runtime = js.get_static(api, "runtime")?;
    let admission = js.get_static(&runtime, "historyAdmission")?;
    let global = js.global()?;
    let packet = js.call_static(&js.get_static(&global, "JSON")?, "stringify", &[fields])?;
    let data = js.invoke(&admission, &runtime, &[packet])?;
    let decoded = js.call_static(&js.get_static(&global, "JSON")?, "parse", &[data])?;
    if js.truthy(&js.get_static(&decoded, "error")?) {
        let host = js.get_static(api, "hostError")?;
        return Err(js.throw(js.invoke(&host, &js.undefined(), &[js.get_static(&decoded, "error")?])?));
    }
    let object = js.get_static(&global, "Object")?;
    let freeze = js.get_static(&object, "freeze")?;
    let resolved = js.invoke(&freeze, &object, &[js.get_static(&decoded, "limits")?])?;
    let owner = js.get_static(api, "owner")?;
    js.call_static(
        &js.get_static(api, "historyLimits")?,
        "set",
        &[owner.clone(), resolved.clone()],
    )?;
    let initial = js.get_static(api, "initialHistory")?;
    js.invoke(
        &initial,
        &js.undefined(),
        &[
            owner,
            decoded,
            js.get_static(&runtime, "RunHistoryHandle")?,
            js.bind_private(&js.get_static(api, "create")?, &[js.undefined(), resolved])?,
        ],
    )
}
