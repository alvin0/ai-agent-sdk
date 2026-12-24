//! A public History over a journal that a run or a session engine owns.
//! JS holds the published rows, so each row keeps its identity.
use super::{Js, JsResult, number};
use crate::js_glue::{callback::bind_methods, image_retention_options::engine_images};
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
    pub successor: Option<Successor<V>>,
}

/// Callbacks of a session: the History that answers once the session stops
/// using its journal, and one that makes it.
pub(in crate::js_glue) struct Successor<V> {
    pub current: V,
    pub make: V,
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
        ("pruned", js.number(0.0)),
    ])?;
    if let Some(Successor { current, make }) = link.successor {
        js.extend(&state, &[("current", current), ("make", make)])?;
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
            return Ok(current);
        }
        self.js.invoke(&current, &self.js.undefined(), &[])
    }
    fn images(&self, request: J::Value) -> JsResult<J> {
        let js = self.js;
        let request = js.record_static(&[
            ("after", js.number(0.0)),
            ("surface", js.boolean(false)),
            ("images", request),
        ])?;
        self.port("historyView", &[js.stringify(request)?])
    }
    /// The journal takes the new policy, so its sessions keep sharing one journal.
    fn configure(&self, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let policy = self.host("resolveImageRetention", &[input])?;
        let images = if js.is_undefined(&policy) {
            js.null()
        } else {
            engine_images(js, &policy, &self.host("imagePlaceholderHandle", &[])?)?
        };
        self.images(js.record_static(&[("configure", images)])?)?;
        js.set_static(&self.state, "policy", &policy)?;
        Ok(js.undefined())
    }
    fn record(&self, metrics: &J::Value) -> JsResult<J> {
        let js = self.js;
        let [images, saved] = js.read_slots(metrics, ["imagesPruned", "bytesSaved"])?;
        let counts = js.record_static(&[("images", images), ("saved", saved)])?;
        self.images(js.record_static(&[("record", counts)])?)?;
        Ok(js.undefined())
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
            let make = self.get("make")?;
            if js.is_undefined(&make) {
                return self.configure(first);
            }
            closed = js.invoke(&make, &js.undefined(), &[])?;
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
            "recordImageRetention" if !js.is_undefined(&self.get("policy")?) => self.record(&input),
            "imageRetentionSnapshot" if !js.is_undefined(&self.get("policy")?) => {
                self.host("parseFrozen", &[self.images(js.string("report"))?])
            }
            _ => Ok(js.undefined()),
        }
    }
    /// Publish new rows. The first object published for a row stays.
    fn accept(&self, rows: J::Value) -> JsResult<J> {
        self.host("accept", &[self.state.clone(), rows])
    }
    /// A row that lost an image gets a new object. The others keep theirs.
    fn replace(&self, changed: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        if js.is_undefined(changed) {
            return Ok(());
        }
        let published = self.get("published")?;
        for row in js.elements(&self.host("freezePacket", from_ref(changed))?)? {
            let position = number(js, &js.get_static(&row, "seq")?) - 1.0;
            js.set(&published, &position.to_string(), &row)?;
        }
        Ok(())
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
        let [after, policy, mut pruned] = js.read_slots(&self.state, ["contiguous", "policy", "pruned"])?;
        if js.is_undefined(&policy) {
            pruned = js.undefined();
        }
        let request = js.record_static(&[("after", after), ("surface", js.boolean(surface)), ("pruned", pruned)])?;
        let batch = js.parse(self.port("historyView", &[js.stringify(request)?])?)?;
        let [rows, sequences, changed, pruned] = js.read_slots(&batch, ["rows", "surface", "changed", "pruned"])?;
        self.accept(self.host("freezePacket", &[rows])?)?;
        if !js.is_undefined(&pruned) {
            js.set_static(&self.state, "pruned", &pruned)?;
            self.replace(&changed)?;
        }
        if js.nullish(&sequences) {
            return js.array(&[]);
        }
        Ok(sequences)
    }
}
