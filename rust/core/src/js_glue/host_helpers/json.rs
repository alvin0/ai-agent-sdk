//! Bounded lossless JSON snapshots: a frozen clone made without running accessors or
//! serialization hooks, with each bound decided by the caller's `bound` check when one is given.

use super::super::{Js, JsResult, Type};

const BOUND: &str = "JSON data exceeds its bound";
const ARRAY_BOUND: &str = "JSON array exceeds its bound";
const FIELD_BOUND: &str = "JSON object fields exceed their bound";

#[derive(Clone, Copy)]
enum Limit {
    Nodes,
    Depth,
    ArrayItems,
    ObjectFields,
    KeyBytes,
    Bytes,
}

impl Limit {
    fn spec(self) -> (&'static str, &'static str) {
        match self {
            Self::Nodes => ("maxNodes", BOUND),
            Self::Depth => ("maxDepth", BOUND),
            Self::ArrayItems => ("maxArrayItems", ARRAY_BOUND),
            Self::ObjectFields => ("maxObjectFields", FIELD_BOUND),
            Self::KeyBytes => ("maxKeyBytes", "JSON object key exceeds its bound"),
            Self::Bytes => ("maxBytes", "JSON data exceeds its byte bound"),
        }
    }
}

struct Snapshot<J: Js> {
    js: J,
    limits: J::Value,
    bound: J::Value,
    nodes: f64,
    seen: J::Value,
    object: J::Value,
    reflect: J::Value,
    number: J::Value,
}

/// `snapshotJsonValue`, or `snapshotJsonObject` when `object_only` is set.
pub(super) fn snapshot<J: Js>(js: J, [value, limits, bound]: [J::Value; 3], object_only: bool) -> JsResult<J> {
    let mut state = Snapshot {
        js,
        limits,
        bound,
        nodes: 0.0,
        seen: js.new_instance("Set", &[])?,
        object: js.global_value("Object")?,
        reflect: js.global_value("Reflect")?,
        number: js.global_value("Number")?,
    };
    let snapshot = state.clone_value(value, 0.0)?;
    let text = js.call(&js.global_value("JSON")?, "stringify", std::slice::from_ref(&snapshot))?;
    let bytes = js
        .utf8_bytes(&text)
        .ok_or_else(|| js.error("TypeError", "Invalid encoded JSON byte length"))?;
    state.check(Limit::Bytes, bytes)?;
    if object_only && (js.type_of(&snapshot) != Type::Object || js.is_array(&snapshot)?) {
        return Err(js.error("TypeError", "Expected a JSON object"));
    }
    Ok(snapshot)
}

impl<J: Js> Snapshot<J> {
    /// Reject when `observed > limits[key]`, or require a supplied bound check to return true.
    fn check(&self, limit: Limit, observed: f64) -> JsResult<J, ()> {
        let js = self.js;
        let (key, message) = limit.spec();
        let maximum = js.get_static(&self.limits, key)?;
        let accepted = if js.is_undefined(&self.bound) {
            let maximum = match js.numeric(&maximum) {
                Some(number) => number,
                None => {
                    let value = js.invoke(&self.number, &js.undefined(), &[maximum])?;
                    js.numeric(&value)
                        .ok_or_else(|| js.error("TypeError", "Invalid JSON snapshot limit"))?
                }
            };
            observed.partial_cmp(&maximum) != Some(std::cmp::Ordering::Greater)
        } else {
            let kind = if matches!(limit, Limit::ArrayItems) { 1.0 } else { 0.0 };
            let decided = js.invoke(
                &self.bound,
                &js.undefined(),
                &[js.number(kind), js.number(observed), maximum],
            )?;
            js.equal(&decided, &js.boolean(true))
        };
        if accepted {
            Ok(())
        } else {
            Err(js.error("TypeError", message))
        }
    }

    fn clone_value(&mut self, input: J::Value, depth: f64) -> JsResult<J> {
        let js = self.js;
        self.nodes += 1.0;
        self.check(Limit::Nodes, self.nodes)?;
        self.check(Limit::Depth, depth)?;
        match js.type_of(&input) {
            Type::Null | Type::Boolean | Type::String => Ok(input),
            Type::Number if js.numeric(&input).is_some_and(f64::is_finite) => Ok(input),
            Type::Number => Err(js.error("TypeError", "JSON number must be finite")),
            _ if js.is_array(&input)? => self.guarded(input, depth, true),
            Type::Object => self.guarded(input, depth, false),
            _ => Err(js.error("TypeError", "JSON data contains an unsupported value")),
        }
    }

    /// Clones a container while it is on the `seen` path, which a cycle would revisit.
    fn guarded(&mut self, source: J::Value, depth: f64, array: bool) -> JsResult<J> {
        let js = self.js;
        if !array {
            let prototype = js.call_static(&self.object, "getPrototypeOf", std::slice::from_ref(&source))?;
            let plain = js.get_static(&self.object, "prototype")?;
            if !js.equal(&prototype, &plain) && js.type_of(&prototype) != Type::Null {
                return Err(js.error("TypeError", "JSON object must be plain"));
            }
        }
        if js.truthy(&js.call_static(&self.seen, "has", std::slice::from_ref(&source))?) {
            return Err(js.error("TypeError", "JSON data is cyclic"));
        }
        js.call_static(&self.seen, "add", std::slice::from_ref(&source))?;
        let result = if array {
            self.clone_array(&source, depth)
        } else {
            self.clone_object(&source, depth)
        };
        js.call_static(&self.seen, "delete", &[source])?;
        result
    }

    fn clone_array(&mut self, source: &J::Value, depth: f64) -> JsResult<J> {
        let js = self.js;
        let length = self.own_data(source, js.string("length"))?;
        let count = js
            .numeric(&length)
            .filter(|count| js.type_of(&length) == Type::Number && safe_index(*count));
        let Some(count) = count else {
            return Err(js.error("TypeError", ARRAY_BOUND));
        };
        self.check(Limit::ArrayItems, count)?;
        let result = js.array(&[])?;
        let mut index = 0.0;
        while index < count {
            let key = index.to_string();
            let item = self.own_data(source, js.string(&key))?;
            js.set(&result, &key, &self.clone_value(item, depth + 1.0)?)?;
            index += 1.0;
        }
        js.call_static(&self.object, "freeze", &[result])
    }

    fn clone_object(&mut self, source: &J::Value, depth: f64) -> JsResult<J> {
        let js = self.js;
        let keys = js.elements(&js.call_static(&self.reflect, "ownKeys", std::slice::from_ref(source))?)?;
        if keys.iter().any(|key| js.type_of(key) != Type::String) {
            return Err(js.error("TypeError", FIELD_BOUND));
        }
        let fields = u32::try_from(keys.len()).map_err(|_| js.error("TypeError", FIELD_BOUND))?;
        self.check(Limit::ObjectFields, f64::from(fields))?;
        let result = js.call_static(&self.object, "create", &[js.null()])?;
        for key in keys {
            let bytes = js
                .utf8_bytes(&key)
                .ok_or_else(|| js.error("TypeError", "Invalid JSON object key"))?;
            self.check(Limit::KeyBytes, bytes)?;
            let item = self.own_data(source, key.clone())?;
            let item = self.clone_value(item, depth + 1.0)?;
            js.call_static(&self.reflect, "set", &[result.clone(), key, item])?;
        }
        js.call_static(&self.object, "freeze", &[result])
    }

    /// An own data property value; missing slots and accessors are rejected.
    fn own_data(&self, source: &J::Value, key: J::Value) -> JsResult<J> {
        let js = self.js;
        let descriptor = js.call_static(&self.object, "getOwnPropertyDescriptor", &[source.clone(), key])?;
        if js.is_undefined(&descriptor) {
            return Err(js.error("TypeError", "JSON arrays must not be sparse"));
        }
        if !js.has(&descriptor, "value")? {
            return Err(js.error("TypeError", "JSON data must not use accessors"));
        }
        js.get_static(&descriptor, "value")
    }
}

/// A non-negative safe integer.
fn safe_index(count: f64) -> bool {
    count.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(&count)
}
