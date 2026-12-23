//! Keep first appends in the session journal until a richer operation or
//! reentrant callback requires materialization. The bound method owns all JS
//! references so that a journal and its owner can be collected together.
use super::{Js, JsResult, bind_methods, freeze, number};
use std::{cell::Cell, rc::Rc};

/// Scalars of the open journal. They hold no JS reference, so Rust owns them.
struct Progress {
    seq: Cell<f64>,
    bytes: Cell<f64>,
    reading: Cell<bool>,
}

struct Initial<J: Js> {
    js: J,
    api: J::Value,
    state: J::Value,
    progress: Rc<Progress>,
}

fn open<J: Js>(js: J, api: &J::Value, [owner, admission, limits, handle]: [J::Value; 4]) -> JsResult<J> {
    let progress = Rc::new(Progress {
        seq: Cell::new(number(js, &js.get_static(&admission, "first")?)),
        bytes: Cell::new(0.),
        reading: Cell::new(false),
    });
    let state = js.record_static(&[
        ("owner", owner),
        ("admission", admission),
        ("limits", limits),
        ("handle", handle),
        ("current", js.undefined()),
        ("journal", js.undefined()),
        ("transfer", js.object()?),
        ("rows", js.array(&[])?),
        ("cached", js.undefined()),
    ])?;
    bind_methods(
        js,
        (api, &state),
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
        move |api, state, name, args| {
            Initial {
                js,
                api,
                state,
                progress: Rc::clone(&progress),
            }
            .method(name, args)
        },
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
    fn record(&self) -> JsResult<J> {
        let owner = self.get("owner")?;
        self.js.call_static(&self.hook("histories")?, "get", &[owner])
    }
    fn method(&self, key: &'static str, [first, second]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        let current = self.get("current")?;
        match key {
            "append" => {
                let op = if js.is_undefined(&second) {
                    js.get_static(&self.get("admission")?, "surface")?
                } else {
                    second
                };
                if self.progress.reading.get() || js.truthy(&current) || !self.intrinsic_hosts()? {
                    return js.call_static(&self.materialize()?, "append", &[first, op]);
                }
                self.progress.reading.set(true);
                let result = self.capture(first, op);
                self.progress.reading.set(false);
                result
            }
            "entries" if !js.truthy(&current) => self.snapshot(),
            "generation" => {
                let value = js.opt_call(&current, key, &[])?;
                if js.nullish(&value) {
                    js.get_static(&self.get("admission")?, "generation")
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
    /// The plain copy stands in for the host clone and freeze only while the
    /// application has replaced neither.
    fn intrinsic_hosts(&self) -> JsResult<J, bool> {
        let js = self.js;
        let hooks = self.hook("historyJournalHooks")?;
        let clone = js.global_value("structuredClone")?;
        Ok(js.truthy(&clone)
            && js.equal(&clone, &js.get_object_static(&hooks, "cloneForIndexing")?)
            && js.equal(
                &js.get_static(&js.global_value("Object")?, "freeze")?,
                &js.get_object_static(&hooks, "freezeEntries")?,
            ))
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
        }
        Ok(entries)
    }
    fn materialize(&self) -> JsResult<J> {
        let js = self.js;
        let current = self.get("current")?;
        if js.truthy(&current) {
            return Ok(current);
        }
        let object = js.global_value("Object")?;
        let hooks = js.call_static(&object, "create", std::slice::from_ref(&self.api))?;
        js.define(&hooks, "transfer", &self.get("transfer")?)?;
        let host = super::create(js, hooks, self.get("owner")?, self.get("limits")?)?;
        let rows = self.get("rows")?;
        if js.truthy(&js.get_static(&rows, "length")?) {
            let validation = super::validate(js, &self.api, &rows)?;
            let payload = js.record_static(&[
                ("entries", rows.clone()),
                ("bytes", js.number(self.progress.bytes.get())),
                ("validation", validation),
            ])?;
            js.call_static(&host, "hydrate", &[payload])?;
        }
        let prior = take(js, &self.record()?)?;
        if !js.nullish(&prior) {
            js.opt_call(&js.get_static(&prior, "journal")?, "free", &[])?;
        }
        self.set("journal", &js.undefined())?;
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
        let source = js.record_static(&[
            ("seq", js.number(self.progress.seq.get())),
            ("event", event),
            ("surfaceOp", op),
        ])?;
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
        Ok(row)
    }
    fn admit(&self, packet: &J::Value, graph: &J::Value) -> JsResult<J, bool> {
        let js = self.js;
        let facts = js.get_static(graph, "facts")?;
        let arrays = js.get_static(graph, "arrays")?;
        let journal = self.get("journal")?;
        if js.truthy(&journal) {
            let receipt = js.call_static(&journal, "captureReceipt", &[packet.clone(), facts, arrays])?;
            let receipt = js.text(&receipt).unwrap_or_default();
            let Ok(Some((seq, bytes))) = serde_json::from_str::<Option<(f64, f64)>>(&receipt) else {
                return Ok(false);
            };
            self.progress.seq.set(seq);
            self.progress.bytes.set(bytes);
        } else {
            let limits = js.stringify(self.get("limits")?)?;
            let comma = || js.string(",");
            let parts = [
                limits,
                comma(),
                facts,
                comma(),
                arrays,
                comma(),
                packet.clone(),
                js.string("]"),
            ];
            let first = js.call_static(&js.string("["), "concat", &parts)?;
            let handle = capture(self.js, &self.get("handle")?, first)?;
            self.set("journal", &handle)?;
            if !js.truthy(&handle) {
                return Ok(false);
            }
            let next = js.get_static(&self.get("admission")?, "afterFirst")?;
            self.progress.seq.set(number(js, &next));
            let bytes = self.invoke("historyByteLength", std::slice::from_ref(packet))?;
            self.progress.bytes.set(number(js, &bytes));
            let rows = self.get("rows")?;
            let entry = js.record_static(&[("journal", handle), ("rows", rows)])?;
            js.set_static(&self.record()?, "initial", &entry)?;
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

/// Hand an unmaterialized journal to its next owner exactly once.
pub(super) fn take<J: Js>(js: J, record: &J::Value) -> JsResult<J> {
    let initial = js.get_static(record, "initial")?;
    js.set_static(record, "initial", &js.undefined())?;
    Ok(initial)
}

pub(super) fn admit<J: Js>(js: J, api: &J::Value, args: &J::Value) -> JsResult<J> {
    let [owner, limits, runtime] = js.read_slots(args, ["2", "3", "4"])?;
    let slots = js.read_slots(&limits, ["maxEntries", "maxEntryBytes", "maxBytes"])?;
    let fields = js.call_static(&js.array(&slots)?, "map", &[js.get_static(api, "captureLimit")?])?;
    let admission = js.get_static(&runtime, "historyAdmission")?;
    let data = js.invoke(&admission, &runtime, &[js.stringify(fields)?])?;
    let decoded = js.parse(data)?;
    let error = js.get_static(&decoded, "error")?;
    if js.truthy(&error) {
        return Err(js.throw(js.call_static(api, "hostError", &[error])?));
    }
    let resolved = freeze(js, js.get_static(&decoded, "limits")?)?;
    let record = js.record_static(&[("limits", resolved.clone())])?;
    js.call_static(&js.get_static(api, "histories")?, "set", &[owner.clone(), record])?;
    let handle = js.get_static(&runtime, "RunHistoryHandle")?;
    open(js, api, [owner, decoded, resolved, handle])
}
