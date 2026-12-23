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
    path: Vec<J::Value>,
    plain: J::Value,
    object: J::Value,
    reflect: J::Value,
    number: J::Value,
}

/// `snapshotJsonValue`, or `snapshotJsonObject` when `object_only` is set.
pub(super) fn snapshot<J: Js>(js: J, [value, limits, bound]: [J::Value; 3], object_only: bool) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let mut state = Snapshot {
        js,
        limits,
        bound,
        nodes: 0.0,
        path: Vec::new(),
        plain: js.get_static(&object, "prototype")?,
        object,
        reflect: js.global_value("Reflect")?,
        number: js.global_value("Number")?,
    };
    let snapshot = state.clone_value(value, 0.0)?;
    let text = js.call_static(&js.global_value("JSON")?, "stringify", std::slice::from_ref(&snapshot))?;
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
    fn invalid(&self, message: &str) -> J::Error {
        self.js.error("TypeError", message)
    }

    /// Reject when `observed > limits[key]`, or require a supplied bound check to return true.
    fn check(&mut self, limit: Limit, observed: f64) -> JsResult<J, ()> {
        let js = self.js;
        let (key, message) = limit.spec();
        let maximum = js.get_static(&self.limits, key)?;
        let accepted = if js.is_undefined(&self.bound) {
            let maximum = match js.numeric(&maximum) {
                Some(number) => number,
                None => {
                    let value = js.invoke(&self.number, &js.undefined(), &[maximum])?;
                    js.numeric(&value)
                        .ok_or_else(|| self.invalid("Invalid JSON snapshot limit"))?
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
        if accepted { Ok(()) } else { Err(self.invalid(message)) }
    }

    fn clone_value(&mut self, input: J::Value, depth: f64) -> JsResult<J> {
        let js = self.js;
        self.nodes += 1.0;
        self.check(Limit::Nodes, self.nodes)?;
        self.check(Limit::Depth, depth)?;
        match js.type_of(&input) {
            Type::Null | Type::Boolean | Type::String => Ok(input),
            Type::Number if js.numeric(&input).is_some_and(f64::is_finite) => Ok(input),
            Type::Number => Err(self.invalid("JSON number must be finite")),
            Type::Object => self.guarded(input, depth),
            // The array check throws for a revoked proxy of a function.
            _ => match js.is_array(&input) {
                Ok(_) => Err(self.invalid("JSON data contains an unsupported value")),
                Err(error) => Err(error),
            },
        }
    }

    /// The prototype of an object. None for an array.
    fn prototype(&self, source: &J::Value) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if js.is_array(source)? {
            return Ok(None);
        }
        js.call_static(&self.object, "getPrototypeOf", std::slice::from_ref(source))
            .map(Some)
    }

    /// Clones a container while it is on the path, which a cycle would revisit.
    fn guarded(&mut self, source: J::Value, depth: f64) -> JsResult<J> {
        let js = self.js;
        let prototype = self.prototype(&source)?;
        if prototype
            .as_ref()
            .is_some_and(|value| js.type_of(value) != Type::Null && !js.equal(value, &self.plain))
        {
            return Err(self.invalid("JSON object must be plain"));
        }
        if self.path.iter().any(|outer| js.equal(outer, &source)) {
            return Err(self.invalid("JSON data is cyclic"));
        }
        self.path.push(source.clone());
        let result = if prototype.is_none() {
            self.clone_array(&source, depth)
        } else {
            self.clone_object(&source, depth)
        };
        self.path.pop();
        result
    }

    fn clone_array(&mut self, source: &J::Value, depth: f64) -> JsResult<J> {
        let js = self.js;
        let length = self.own_data(source, js.string("length"))?;
        let count = js
            .numeric(&length)
            .filter(|count| js.type_of(&length) == Type::Number && safe_index(*count));
        let Some(count) = count else {
            return Err(self.invalid(ARRAY_BOUND));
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
            return Err(self.invalid(FIELD_BOUND));
        }
        let fields = u32::try_from(keys.len()).map_err(|_| self.invalid(FIELD_BOUND))?;
        self.check(Limit::ObjectFields, f64::from(fields))?;
        let result = js.call_static(&self.object, "create", &[js.null()])?;
        for key in keys {
            let bytes = js
                .utf8_bytes(&key)
                .ok_or_else(|| self.invalid("Invalid JSON object key"))?;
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
            return Err(self.invalid("JSON arrays must not be sparse"));
        }
        if !js.has(&descriptor, "value")? {
            return Err(self.invalid("JSON data must not use accessors"));
        }
        js.get_static(&descriptor, "value")
    }
}

/// A non-negative safe integer.
fn safe_index(count: f64) -> bool {
    count.fract() == 0.0 && (0.0..=9_007_199_254_740_991.0).contains(&count)
}
