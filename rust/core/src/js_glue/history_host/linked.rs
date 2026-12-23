//! A public History over a journal that a run or a session engine owns.
//! JS holds the published rows, so each row keeps its identity.
use super::{Js, JsResult, number};
use crate::js_glue::callback::bind_methods;
use std::slice::from_ref;

const METHODS: &[&str] = &[
    "append",
    "appendBatch",
    "entries",
    "messages",
    "surface",
    "generation",
    "snapshot",
    "configureImageRetention",
    "imageRetentionPolicy",
    "imageRetentionSnapshot",
    "recordImageRetention",
];

pub(in crate::js_glue) struct Link<V> {
    pub port: V,
    /// The public History to serve, or nothing for a new one.
    pub owner: V,
    pub rows: V,
    pub offset: f64,
    pub policy: V,
    pub successor: Successor<V>,
}

/// The History that answers once this one stops using the engine's journal.
pub(in crate::js_glue) enum Successor<V> {
    /// The owner's own copy, made when its retention is configured.
    Copy { limits: V },
    /// Callbacks of a session: the current successor, and one that makes it.
    Session { current: V, make: V },
}

pub(in crate::js_glue) fn link<J: Js>(js: J, api: &J::Value, link: Link<J::Value>) -> JsResult<J> {
    let rows = if js.nullish(&link.rows) {
        js.array(&[])?
    } else {
        js.call_static(&link.rows, "slice", &[])?
    };
    let owner = if js.nullish(&link.owner) {
        let prototype = js.get_static(&js.get_static(api, "History")?, "prototype")?;
        js.call_static(&js.global_value("Object")?, "create", &[prototype])?
    } else {
        link.owner
    };
    let state = js.record_static(&[
        ("port", link.port),
        ("contiguous", js.get_static(&rows, "length")?),
        ("published", rows),
        ("offset", js.number(link.offset)),
        ("policy", link.policy),
        ("copy", js.undefined()),
    ])?;
    match link.successor {
        Successor::Copy { limits } => js.extend(&state, &[("owner", owner.clone()), ("limits", limits)])?,
        Successor::Session { current, make } => js.extend(&state, &[("current", current), ("make", make)])?,
    }
    let host = bind_methods(js, (api, &state), METHODS, move |api, state, name, args| {
        Linked { js, api, state }.method(name, args)
    })?;
    js.set_static(&owner, "host", &host)?;
    Ok(owner)
}

struct Linked<J: Js> {
    js: J,
    api: J::Value,
    state: J::Value,
}

impl<J: Js> Linked<J> {
    fn get(&self, key: &'static str) -> JsResult<J> {
        self.js.get_static(&self.state, key)
    }
    fn host(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.api, name, args)
    }
    fn port(&self, name: &'static str, args: &[J::Value]) -> JsResult<J> {
        self.js.call_static(&self.get("port")?, name, args)
    }
    fn successor(&self) -> JsResult<J> {
        let current = self.get("current")?;
        if self.js.is_undefined(&current) {
            return self.get("copy");
        }
        self.js.invoke(&current, &self.js.undefined(), &[])
    }
    fn make_successor(&self) -> JsResult<J> {
        let js = self.js;
        let make = self.get("make")?;
        if !js.is_undefined(&make) {
            return js.invoke(&make, &js.undefined(), &[]);
        }
        let snapshot = js.call_static(&self.get("owner")?, "snapshot", &[])?;
        let copy = js.call_static(
            &js.get_static(&self.api, "History")?,
            "fromSnapshot",
            &[snapshot, self.get("limits")?],
        )?;
        js.set_static(&self.state, "copy", &copy)?;
        Ok(copy)
    }
    fn method(&self, name: &'static str, [first, second]: [J::Value; 2]) -> JsResult<J> {
        let js = self.js;
        if name == "append" {
            let write = js.record_static(&[("event", first)])?;
            if !js.is_undefined(&second) {
                js.extend(&write, &[("surfaceOp", second)])?;
            }
            let rows = self.method("appendBatch", [js.array(&[write])?, js.undefined()])?;
            return js.get_static(&rows, "0");
        }
        if name == "messages" {
            return self.host("messages", &[self.method("surface", [first, second])?]);
        }
        let mut closed = self.successor()?;
        if name == "configureImageRetention" && js.nullish(&closed) {
            closed = self.make_successor()?;
        }
        if js.nullish(&closed) {
            return self.open_method(name, first);
        }
        let input = match name {
            "appendBatch" | "configureImageRetention" | "recordImageRetention" => from_ref(&first),
            _ => &[],
        };
        let answer = js.call_static(&closed, name, input)?;
        match name {
            "entries" => self.accept(answer),
            "generation" | "snapshot" | "imageRetentionPolicy" | "imageRetentionSnapshot" if js.nullish(&answer) => {
                self.open_method(name, first)
            }
            _ => Ok(answer),
        }
    }
    fn open_method(&self, name: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        match name {
            "appendBatch" => self.append(input),
            "entries" => {
                self.view(false)?;
                js.freeze_object(js.call_static(&self.get("published")?, "slice", &[])?)
            }
            "surface" => self.host("nodes", &[self.get("published")?, self.view(true)?]),
            "generation" => {
                let own = number(js, &self.port("historyGeneration", &[])?);
                Ok(js.number(own + number(js, &self.get("offset")?)))
            }
            "snapshot" => self.host("freezePacket", &[js.parse(self.port("snapshot", &[])?)?]),
            "imageRetentionPolicy" => self.get("policy"),
            "imageRetentionSnapshot" if !js.is_undefined(&self.get("policy")?) => {
                let request = js.string(r#"{"after":0,"surface":false,"images":true}"#);
                self.host("parseFrozen", &[self.port("historyView", &[request])?])
            }
            _ => Ok(js.undefined()),
        }
    }
    /// Publish new rows. The first object published for a row stays.
    fn accept(&self, rows: J::Value) -> JsResult<J> {
        self.host("accept", &[self.state.clone(), rows])
    }
    fn append(&self, writes: J::Value) -> JsResult<J> {
        let js = self.js;
        let reply = self.host("parseFrozen", &[self.port("historyAppend", &[js.stringify(writes)?])?])?;
        let [key, args] = js.read_slots(&reply, ["key", "args"])?;
        let value = js.get_static(&args, "0")?;
        match js.text(&key).as_deref() {
            Some("accept") => self.accept(value),
            Some("range") => Err(js.throw(js.named_error("RangeError", value)?)),
            _ => Err(js.throw(js.named_error("TypeError", value)?)),
        }
    }
    /// Publish the rows after the known window. Return the surface sequences.
    fn view(&self, surface: bool) -> JsResult<J> {
        let js = self.js;
        let request = js.record_static(&[("after", self.get("contiguous")?), ("surface", js.boolean(surface))])?;
        let batch = js.parse(self.port("historyView", &[js.stringify(request)?])?)?;
        let [rows, sequences] = js.read_slots(&batch, ["rows", "surface"])?;
        self.accept(self.host("freezePacket", &[rows])?)?;
        if js.nullish(&sequences) {
            return js.array(&[]);
        }
        Ok(sequences)
    }
}
