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

fn schema_bounds() -> [f64; 6] {
    use crate::tool::limits::{
        SCHEMA_ARRAY_ITEMS, SCHEMA_BYTES, SCHEMA_DEPTH, SCHEMA_FIELDS, SCHEMA_KEY_BYTES, SCHEMA_NODES,
    };
    [
        SCHEMA_NODES,
        SCHEMA_DEPTH,
        SCHEMA_ARRAY_ITEMS,
        SCHEMA_FIELDS,
        SCHEMA_KEY_BYTES,
        SCHEMA_BYTES,
    ]
    .map(f64::from)
}

struct Snapshot<J: Js> {
    js: J,
    limits: J::Value,
    bound: J::Value,
    exceeded: Option<Limit>,
    invalid: bool,
    nodes: f64,
    schema: Option<[f64; 6]>,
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
        exceeded: None,
        invalid: false,
        nodes: 0.0,
        schema: None,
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
    fn invalid(&mut self, message: &str) -> J::Error {
        self.invalid = true;
        self.js.error("TypeError", message)
    }

    /// Reject when `observed > limits[key]`, or require a supplied bound check to return true.
    fn check(&mut self, limit: Limit, observed: f64) -> JsResult<J, ()> {
        let js = self.js;
        let (key, message) = limit.spec();
        if let Some(bounds) = self.schema {
            // int32y schema-snapshot.ts:42-46. User bounds stop the walk.
            // Fixed violations are classified afterwards in receipt order.
            let index = limit as usize;
            if schema_bounds().get(index).is_some_and(|max| observed > *max)
                && self.exceeded.is_none_or(|earlier| index < earlier as usize)
            {
                self.exceeded = Some(limit);
            }
            return if bounds.get(index).is_some_and(|max| observed > *max) {
                Err(self.invalid("Invalid JSON snapshot facts"))
            } else {
                Ok(())
            };
        }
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
            _ if js.is_array(&input)? => self.guarded(input, depth, true),
            Type::Object => self.guarded(input, depth, false),
            _ => Err(self.invalid("JSON data contains an unsupported value")),
        }
    }

    /// Clones a container while it is on the `seen` path, which a cycle would revisit.
    fn guarded(&mut self, source: J::Value, depth: f64, array: bool) -> JsResult<J> {
        let js = self.js;
        if !array {
            let prototype = js.call_static(&self.object, "getPrototypeOf", std::slice::from_ref(&source))?;
            let plain = js.get_static(&self.object, "prototype")?;
            if !js.equal(&prototype, &plain) && js.type_of(&prototype) != Type::Null {
                return Err(self.invalid("JSON object must be plain"));
            }
        }
        if js.truthy(&js.call_static(&self.seen, "has", std::slice::from_ref(&source))?) {
            return Err(self.invalid("JSON data is cyclic"));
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
    fn own_data(&mut self, source: &J::Value, key: J::Value) -> JsResult<J> {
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

/// Use the same descriptor walk for tools, with the intrinsics captured by
/// the module and fixed Rust bounds. No schema values cross as JSON.
pub(super) fn schema<J: Js>(js: J, [input, limits, definition]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    use Limit::{ArrayItems, Bytes, Depth, KeyBytes, Nodes, ObjectFields};
    let mut bounds = schema_bounds();
    if !js.is_undefined(&limits) {
        for (limit, bound) in [Nodes, Depth, ArrayItems, ObjectFields, KeyBytes, Bytes]
            .into_iter()
            .zip(&mut bounds)
        {
            let maximum = js.get_static(&limits, limit.spec().0)?;
            *bound = js.numeric(&maximum).unwrap_or(f64::NAN);
        }
    }
    let mut capture = Snapshot {
        js,
        limits,
        bound: js.undefined(),
        exceeded: None,
        invalid: false,
        nodes: 0.,
        schema: Some(bounds),
        seen: js.new_instance("Set", &[])?,
        object: hooks.clone(),
        reflect: hooks.clone(),
        number: js.undefined(),
    };
    // Clear a pending host exception before reading the definition facts.
    // Only foreign throws defer to definition errors. Schema violations win.
    let snapshot = (|| {
        let snapshot = capture.clone_value(input, 0.)?;
        let text = js.call_static(&hooks, "stringify", std::slice::from_ref(&snapshot))?;
        capture.check(Bytes, js.utf8_bytes(&text).unwrap_or(f64::INFINITY))?;
        if js.type_of(&snapshot) != Type::Object || js.is_array(&snapshot)? {
            return Err(capture.invalid("Expected a JSON object"));
        }
        Ok(snapshot)
    })();
    if let Some(limit) = capture.exceeded {
        if let Err(error) = snapshot {
            js.caught(error)?;
        }
        return Err(js.error("TypeError", limit.spec().1));
    }
    let snapshot = match snapshot {
        Ok(value) => Ok(value),
        Err(error) if capture.invalid => return Err(error),
        Err(error) => Err(js.caught(error)?),
    };
    if js.is_undefined(&definition) {
        return snapshot.map_err(|cause| js.throw(cause));
    }
    publish(js, snapshot, definition, hooks)
}

// Descriptor errors precede foreign throws. Scalar validation comes last,
// after the optional output schema has been snapshotted and branded.
fn publish<J: Js>(js: J, snapshot: Result<J::Value, J::Value>, definition: J::Value, hooks: J::Value) -> JsResult<J> {
    use crate::tool::definition::{admit_tool, schema_facts};

    let invalid = || {
        js.call_static(&definition, "invalid", &[])
            .map_or_else(|error| error, |value| js.throw(value))
    };
    // Unpack the twelve nibbles in reverse capture order into the existing
    // four-descriptors-per-word schema receipt.
    let packed = js.numeric(&js.get_static(&definition, "facts")?).ok_or_else(invalid)?;
    if !safe_index(packed) || packed >= 281_474_976_710_656.0 {
        return Err(invalid());
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "Validated integral 48-bit descriptor packet"
    )]
    let mut tags = packed as u64;
    let mut facts = [0; 12];
    facts[0] = 10;
    for word in facts[9..].iter_mut().rev() {
        for _ in 0..4 {
            *word = (*word << 8) | (tags & 15) as u32;
            tags >>= 4;
        }
    }
    if !schema_facts(&facts).is_empty() {
        return Err(invalid());
    }
    let parameters = snapshot.map_err(|cause| js.throw(cause))?;
    let mut output = js.get_static(&definition, "outputSchema")?;
    if !js.is_undefined(&output) {
        output = schema(js, [output, js.undefined(), js.undefined()], hooks)?;
        js.call_static(&definition, "markCapturedOutputSchema", std::slice::from_ref(&output))?;
    }
    let [name, description, duration, tokens, control] = js.read_slots(
        &definition,
        ["name", "description", "timeoutMs", "maxOutputTokens", "control"],
    )?;
    let deadline = admit_tool(
        &js.text(&name).ok_or_else(invalid)?,
        &js.text(&description).ok_or_else(invalid)?,
        js.numeric(&duration),
        js.numeric(&tokens),
    );
    if deadline < 0.0 {
        return Err(invalid());
    }
    let timeout = if deadline == 0.0 {
        js.undefined()
    } else {
        js.number(deadline)
    };
    let tool = super::definition::publish(js, &definition, [parameters, timeout, output])?;
    if js.truthy(&control) {
        js.call_static(&definition, "markControl", &[tool])
    } else {
        Ok(tool)
    }
}
