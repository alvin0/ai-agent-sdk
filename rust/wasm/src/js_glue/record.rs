use super::{Js, JsResult, JsValue, Type, Web, primordials};

use std::rc::Rc;
use wasm_bindgen::prelude::wasm_bindgen;

use std::cell::RefCell;

#[wasm_bindgen(module = "/src/js_glue/literals.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = recordTemplate)]
    fn template(keys: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = cloneRecord)]
    fn clone_record(
        shape: &JsValue,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
        d: &JsValue,
        e: &JsValue,
        f: &JsValue,
        g: &JsValue,
        h: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = extendRecord)]
    fn extend_record(
        target: &JsValue,
        shape: &JsValue,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
        d: &JsValue,
        e: &JsValue,
        f: &JsValue,
        g: &JsValue,
        h: &JsValue,
    ) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_name = spreadInto)]
    pub(super) fn spread_into(target: &JsValue, source: &JsValue) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = shortList)]
    fn short_list(count: usize, a: &JsValue, b: &JsValue, c: &JsValue, d: &JsValue) -> JsValue;
    #[wasm_bindgen(catch, js_name = cloneWideRecord)]
    fn clone_wide(
        shape: &JsValue,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
        d: &JsValue,
        e: &JsValue,
        f: &JsValue,
        g: &JsValue,
        h: &JsValue,
        i: &JsValue,
        j: &JsValue,
        k: &JsValue,
        l: &JsValue,
        m: &JsValue,
        n: &JsValue,
        o: &JsValue,
        p: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = extendWideRecord)]
    fn extend_wide(
        target: &JsValue,
        shape: &JsValue,
        start: u32,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
        d: &JsValue,
        e: &JsValue,
        f: &JsValue,
        g: &JsValue,
        h: &JsValue,
        i: &JsValue,
        j: &JsValue,
        k: &JsValue,
        l: &JsValue,
        m: &JsValue,
        n: &JsValue,
        o: &JsValue,
        p: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = bindVariadic)]
    pub(super) fn bind_variadic(target: &JsValue, data: &JsValue, slots: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_name = defineOwn)]
    pub(super) fn define_own(target: &JsValue, key: &JsValue, value: &JsValue) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_name = assignField)]
    pub(super) fn assign(target: &JsValue, key: &JsValue, value: &JsValue) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_name = optionalField)]
    pub(super) fn optional(target: &JsValue, key: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = kindOf)]
    fn kind_of(value: &JsValue) -> u32;
    #[wasm_bindgen(catch, js_name = valueList)]
    fn value_list(
        list: &JsValue,
        count: u32,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
        d: &JsValue,
        e: &JsValue,
        f: &JsValue,
        g: &JsValue,
        h: &JsValue,
        i: &JsValue,
        j: &JsValue,
        k: &JsValue,
        l: &JsValue,
        m: &JsValue,
        n: &JsValue,
        o: &JsValue,
        p: &JsValue,
    ) -> Result<JsValue, JsValue>;
}

// One crossing for each group of sixteen values.
pub(super) fn list(args: &[Value]) -> Result<JsValue, JsValue> {
    let missing = JsValue::UNDEFINED;
    if args.len() <= 4 {
        let mut slots = [&missing; 4];
        for (slot, value) in slots.iter_mut().zip(args) {
            *slot = &value.0;
        }
        let [a, b, c, d] = slots;
        return Ok(short_list(args.len(), a, b, c, d));
    }
    let mut list = JsValue::UNDEFINED;
    for group in args.chunks(16) {
        let count = u32::try_from(group.len()).unwrap_or(16);
        let mut slots = [&missing; 16];
        for (slot, value) in slots.iter_mut().zip(group) {
            *slot = &value.0;
        }
        let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = slots;
        list = value_list(&list, count, a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p)?;
    }
    Ok(list)
}

struct Shape<K> {
    keys: Box<[K]>,
    handle: Rc<JsValue>,
}

// Callers assemble the pair slice on the stack, including conditional fields.
// Only the individual static string addresses (including lengths) are stable.
type Shapes<K> = RefCell<Vec<Vec<Shape<K>>>>;
thread_local! {
    static STATIC: Shapes<&'static str> = RefCell::new((0..1024).map(|_| Vec::new()).collect());
    #[cfg(feature = "sdk-runtime")]
    static DYNAMIC: Shapes<Box<str>> = RefCell::new((0..256).map(|_| Vec::new()).collect());
}

fn make_shape(fields: &[(&str, Value)]) -> Result<Rc<JsValue>, JsValue> {
    let keys: Vec<Value> = fields.iter().map(|(name, _)| JsValue::from_str(name).into()).collect();
    template(&primordials::array(&keys)?).map(Rc::new)
}

fn shape<'a, K: From<&'a str> + 'static>(
    cache: &'static std::thread::LocalKey<Shapes<K>>,
    index: usize,
    fields: &[(&'a str, Value)],
    matches: impl Fn(&K, &str) -> bool,
) -> Result<Rc<JsValue>, JsValue> {
    let hit = cache.with_borrow(|table| {
        let bucket = table.get(index % table.len())?;
        bucket
            .iter()
            .find(|s| s.keys.len() == fields.len() && s.keys.iter().zip(fields).all(|(a, (b, _))| matches(a, b)))
            .map(|s| Rc::clone(&s.handle))
    });
    if let Some(handle) = hit {
        return Ok(handle);
    }
    let handle = make_shape(fields)?;
    if fields.len() > 128 || fields.iter().any(|(name, _)| name.len() > 96) {
        return Ok(handle);
    }
    cache.with_borrow_mut(|table| {
        let slot = index % table.len();
        if let Some(bucket) = table.get_mut(slot) {
            if bucket.len() == 8 {
                bucket.remove(0);
            }
            bucket.push(Shape {
                keys: fields.iter().map(|(k, _)| K::from(*k)).collect(),
                handle: Rc::clone(&handle),
            });
        }
    });
    Ok(handle)
}

fn static_shape(fields: &[(&'static str, Value)]) -> Result<Rc<JsValue>, JsValue> {
    let index = fields
        .iter()
        .fold(0usize, |id, (name, _)| id.rotate_left(5) ^ (name.as_ptr() as usize));
    shape(&STATIC, index ^ (index >> 10), fields, |a, b| std::ptr::eq(*a, b))
}

/// The first `N` values. The record helpers ignore the missing ones.
fn slots<'a, const N: usize>(fields: &'a [(&str, Value)], missing: &'a JsValue) -> [&'a JsValue; N] {
    let mut args = [missing; N];
    for (arg, (_, value)) in args.iter_mut().zip(fields) {
        *arg = &value.0;
    }
    args
}

impl Web {
    pub(super) fn static_literal(self, fields: &[(&'static str, Value)]) -> JsResult<Self> {
        if fields.is_empty() {
            return self.object();
        }
        let shape = static_shape(fields)?;
        Self::clone_literal(&shape, fields)
    }

    /// Assign up to eight fields to an SDK-owned record.
    pub(super) fn extend_literal(target: &Value, fields: &[(&'static str, Value)]) -> JsResult<Self, ()> {
        let shape = static_shape(fields)?;
        let missing = JsValue::UNDEFINED;
        let [a, b, c, d, e, f, g, h] = slots(fields, &missing);
        extend_record(target, &shape, a, b, c, d, e, f, g, h)
    }

    #[cfg(feature = "sdk-runtime")]
    pub(super) fn dynamic_literal(self, fields: &[(&str, Value)]) -> JsResult<Self> {
        if fields.is_empty() {
            return self.object();
        }
        let index = fields
            .iter()
            .fold(0usize, |id, (name, _)| id.wrapping_mul(33) ^ name.len());
        let handle = shape(&DYNAMIC, index, fields, |a, b| a.as_ref() == b)?;
        Self::clone_literal(&handle, fields)
    }

    fn clone_literal(handle: &JsValue, fields: &[(&str, Value)]) -> JsResult<Self> {
        let missing = JsValue::UNDEFINED;
        if fields.len() <= 8 {
            let [a, b, c, d, e, f, g, h] = slots(fields, &missing);
            return clone_record(handle, a, b, c, d, e, f, g, h).map(Into::into);
        }
        let (first, rest) = fields.split_at(fields.len().min(16));
        let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = slots(first, &missing);
        let mut record = clone_wide(handle, a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p)?;
        let mut start = 16;
        for group in rest.chunks(16) {
            let [a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p] = slots(group, &missing);
            record = extend_wide(&record, handle, start, a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p)?;
            start += 16;
        }
        Ok(record.into())
    }
}

// Only explicit intrinsic lookups carry provenance. Sending a value through
// JavaScript drops the tag, even if the caller passes the same builtin back.
#[derive(Clone)]
pub(super) struct Value(pub(super) JsValue, pub(super) Option<&'static str>);
impl From<JsValue> for Value {
    fn from(raw: JsValue) -> Self {
        Self(raw, None)
    }
}
impl std::ops::Deref for Value {
    type Target = JsValue;
    fn deref(&self) -> &JsValue {
        &self.0
    }
}
impl Value {
    pub(super) fn raw(self) -> JsValue {
        self.0
    }
    pub(super) fn member(&self, key: &str) -> Option<Self> {
        primordials::member(self.1?, key).map(Into::into)
    }
}
use super::{builtin, field};
pub(super) fn kind(value: &JsValue) -> Type {
    match kind_of(value) {
        0 => Type::Undefined,
        1 => Type::Null,
        2 => Type::Boolean,
        3 => Type::Number,
        4 => Type::String,
        5 => Type::Object,
        6 => Type::Function,
        _ => Type::Other,
    }
}
impl Web {
    pub(super) fn instance_of(self, value: &Value, constructor: &Value) -> JsResult<Self, bool> {
        if !constructor.is_function() {
            let nullish = self.nullish(constructor);
            let error = primordials::bad_constructor(nullish)?;
            if !nullish {
                define_own(&error, &field("code"), &JsValue::from_str("ERR_NAPI_CONS_FUNCTION"))?;
            }
            return Err(error);
        }
        let symbol = self.get_static(&self.global_value("Symbol")?, "hasInstance")?;
        let mut function = builtin("Reflect", "get", &[constructor, &symbol])?;
        if function.is_null_or_undefined() {
            let prototype = self.get_static(&self.global_value("Function")?, "prototype")?;
            function = builtin("Reflect", "get", &[&prototype, &symbol])?;
        }
        Ok(primordials::invoke(&function, constructor, std::slice::from_ref(value))?.is_truthy())
    }
}
