use super::{Js, JsResult, Node, Type, Value, property::Key, ptr, sys};
use napi::bindgen_prelude::ToNapiValue;

/// An ordinary data field for `napi_define_properties`.
pub(super) fn data_field(name: sys::napi_value, value: sys::napi_value) -> sys::napi_property_descriptor {
    use sys::PropertyAttributes as attr;
    sys::napi_property_descriptor {
        utf8name: ptr::null(),
        name,
        method: None,
        getter: None,
        setter: None,
        value,
        attributes: attr::writable | attr::enumerable | attr::configurable,
        data: ptr::null_mut(),
    }
}

impl Node {
    pub(super) fn primitive(self, value: impl ToNapiValue) -> JsResult<Self, sys::napi_value> {
        // The value is allocated in the current JavaScript callback scope.
        Ok(unsafe { ToNapiValue::to_napi_value(self.0, value)? })
    }

    pub(super) fn read_member(
        self,
        target: &Value,
        raw: sys::napi_value,
        key: Key<'_>,
    ) -> JsResult<Self, sys::napi_value> {
        self.property_receiver(target, raw)
            .and_then(|object| self.property(object, key))
            .or_else(|error| {
                if self.nullish(target)
                    && let Some(diagnostic) = self.diagnostic(None)
                {
                    return self
                        .invoke(
                            &diagnostic,
                            &Value::Undefined,
                            &[target.clone(), self.string(key.text())],
                        )
                        .and_then(|value| self.raw(&value));
                }
                Err(error)
            })
    }

    pub(super) fn read(self, target: &Value, key: Key<'_>) -> JsResult<Self> {
        if let Some(value) = self.method(target, key.text()) {
            return Ok(value);
        }
        self.local(self.read_member(target, self.raw(target)?, key)?, None)
    }

    pub(super) fn call_member(self, target: &Value, key: Key<'_>, args: &[Value]) -> JsResult<Self> {
        if let Some(method) = self.method(target, key.text()) {
            return self.invoke(&method, target, args);
        }
        // The current callback's handle scope already owns the temporary method.
        let receiver = self.raw(target)?;
        let method = self.read_member(target, receiver, key)?;
        self.invoke_raw(method, receiver, args)
    }

    fn property_receiver(self, target: &Value, raw: sys::napi_value) -> JsResult<Self, sys::napi_value> {
        // Node-API property access already applies ToObject. Do not inspect
        // a borrowed receiver just to hand its original handle back to V8.
        if matches!(target, Value::Root(_)) {
            return Ok(raw);
        }
        if self.nullish(target) {
            return Err(self.error("TypeError", "Cannot convert undefined or null to object"));
        }
        self.raw_output(|result| unsafe { sys::napi_coerce_to_object(self.0, raw, result) })
    }

    pub(super) fn observe_raw_promise(self, value: Value, reactions: &[Value; 2]) -> JsResult<Self, ()> {
        let ctor = self.global_value("Promise")?;
        let resolve = self.get_static(&ctor, "resolve")?;
        let promise = self.call_raw(self.raw(&resolve)?, self.raw(&ctor)?, &[value])?;
        // Await observes a foreign thenable during resolution, but never
        // reads a same-realm native promise's shadowing "then" property.
        let then = self
            .member("Promise.prototype", "then")
            .ok_or_else(|| self.error("TypeError", "Missing Promise reaction"))?;
        self.call_raw(self.raw(&then)?, promise, reactions)?;
        Ok(())
    }

    pub(super) fn strictly_equal(self, left: &Value, right: &Value) -> bool {
        match (left, right) {
            (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null) => return true,
            (Value::Boolean(left), Value::Boolean(right)) => return left == right,
            (Value::Number(left), Value::Number(right)) => {
                return left.partial_cmp(right).is_some_and(std::cmp::Ordering::is_eq);
            }
            (Value::Text(left), Value::Text(right)) => return left == right,
            (Value::Root(_), Value::Text(text)) | (Value::Text(text), Value::Root(_))
                if text.is_ascii() && text.len() < 30 =>
            {
                let root = if matches!(left, Value::Root(_)) { left } else { right };
                return self.matches_ascii(root, text.as_bytes());
            }
            (Value::Root(root), Value::Undefined) | (Value::Undefined, Value::Root(root)) => {
                return root.kind() == Type::Undefined;
            }
            (Value::Root(root), Value::Null) | (Value::Null, Value::Root(root)) => {
                return root.kind() == Type::Null;
            }
            (Value::Root(root), Value::Boolean(expected)) | (Value::Boolean(expected), Value::Root(root)) => {
                return root.kind() == Type::Boolean
                    && matches!(root.copied(), Some(Value::Boolean(v)) if v == expected);
            }
            // Two live handles need one engine comparison. Probing both types
            // first costs more than it can save.
            (Value::Root(left), Value::Root(right)) if left.may_match(right) => {}
            _ if self.type_of(left) != self.type_of(right) => return false,
            _ => {}
        }
        let env = self.env();
        let equal = || -> JsResult<Self, bool> { Ok(env.strict_equals(self.returned(left)?, self.returned(right)?)?) };
        equal().unwrap_or(false)
    }

    fn matches_ascii(self, target: &Value, text: &[u8]) -> bool {
        if let Value::Root(root) = target {
            if !root.is_text() {
                return false;
            }
            if let Some(Value::Text(copy)) = root.copied() {
                return copy.as_bytes() == text;
            }
        }
        let Ok(target) = self.raw(target) else {
            return false;
        };
        // The extra space ensures a trailing non-ASCII code point cannot be truncated at the end of the prefix.
        let mut buffer = [0_u8; 36];
        let mut length = 0;
        let status = unsafe {
            sys::napi_get_value_string_utf8(self.0, target, buffer.as_mut_ptr().cast(), buffer.len(), &mut length)
        };
        status == sys::Status::napi_ok && buffer.get(..length) == Some(text)
    }

    pub(super) fn indexed_value(self, target: &Value, index: u32) -> JsResult<Self, Option<Value>> {
        let target = self.raw(target)?;
        let mut present = false;
        self.check(unsafe { sys::napi_has_element(self.0, target, index, &mut present) })?;
        if present {
            self.output(|result| unsafe { sys::napi_get_element(self.0, target, index, result) })
                .map(Some)
        } else {
            Ok(None)
        }
    }

    pub(super) fn utf16_units(self, value: &Value) -> Option<f64> {
        match value {
            Value::Text(text) => Some(text.encode_utf16().count() as f64),
            Value::Root(root) if root.kind() == Type::String => {
                let value = self.raw(value).ok()?;
                let mut length = 0;
                let status =
                    unsafe { sys::napi_get_value_string_utf16(self.0, value, ptr::null_mut(), 0, &mut length) };
                self.check(status).ok()?;
                Some(length as f64)
            }
            _ => None,
        }
    }

    pub(super) fn utf8_size(self, value: &Value) -> Option<f64> {
        let size = match value {
            Value::Text(text) => text.len(),
            Value::Root(root) if root.kind() == Type::String => {
                let value = self.raw(value).ok()?;
                let mut size = 0;
                let status = unsafe { sys::napi_get_value_string_utf8(self.0, value, ptr::null_mut(), 0, &mut size) };
                self.check(status).ok()?;
                size
            }
            _ => return None,
        };
        Some(u32::try_from(size).map_or(f64::INFINITY, f64::from))
    }

    pub(super) fn output(self, action: impl FnOnce(*mut sys::napi_value) -> sys::napi_status) -> JsResult<Self> {
        let raw = self.raw_output(action)?;
        self.root(unsafe { napi::bindgen_prelude::Unknown::from_raw_unchecked(self.0, raw) })
    }

    pub(super) fn raw_output(
        self,
        action: impl FnOnce(*mut sys::napi_value) -> sys::napi_status,
    ) -> JsResult<Self, sys::napi_value> {
        let mut raw = ptr::null_mut();
        self.check(action(&mut raw))?;
        Ok(raw)
    }

    pub(super) fn short_ascii(self, value: sys::napi_value) -> Result<Option<Value>, sys::napi_status> {
        let mut buffer = [0_u8; 512];
        let mut length = 0;
        let status = unsafe {
            sys::napi_get_value_string_utf8(self.0, value, buffer.as_mut_ptr().cast(), buffer.len(), &mut length)
        };
        // A truncated UTF-8 code point can leave unused bytes at the end of the buffer.
        if status != sys::Status::napi_ok {
            return Err(status);
        }
        if length >= buffer.len() - 4 {
            return Ok(None);
        }
        let bytes = buffer.get(..length).ok_or(sys::Status::napi_generic_failure)?;
        if !bytes.is_ascii() {
            return Ok(None);
        }
        Ok(std::str::from_utf8(bytes).ok().map(|text| self.string(text)))
    }

    pub(super) fn has_property(self, target: sys::napi_value, key: Key<'_>) -> JsResult<Self, bool> {
        let mut present = false;
        let key = self.key(key)?;
        self.check(unsafe { sys::napi_has_property(self.0, target, key, &mut present) })?;
        Ok(present)
    }

    /// A property name for one Node-API call in the active callback.
    pub(super) fn key(self, key: Key<'_>) -> JsResult<Self, sys::napi_value> {
        match self.cached_key(key)? {
            Some(key) => Ok(key),
            None => self.primitive(key.text()),
        }
    }

    // Only for SDK-owned records. The descriptor array stays on the stack
    // until Node has consumed the entire batch.
    #[inline(never)]
    pub(super) fn define_fields<'a, const CAPACITY: usize>(
        self,
        object: sys::napi_value,
        fields: &[(&'a str, Value)],
        name: fn(&'a str) -> Key<'a>,
    ) -> JsResult<Self, ()> {
        if fields.len() > CAPACITY {
            return Err(self.error("RangeError", "Property descriptor capacity exceeded"));
        }
        let mut properties = [data_field(ptr::null_mut(), ptr::null_mut()); CAPACITY];
        for ((key, value), property) in fields.iter().zip(&mut properties) {
            property.name = self.key(name(key))?;
            property.value = self.raw(value)?;
        }
        self.check(unsafe { sys::napi_define_properties(self.0, object, fields.len(), properties.as_ptr()) })?;
        Ok(())
    }

    pub(super) fn make_record<'a>(self, fields: &[(&'a str, Value)], name: fn(&'a str) -> Key<'a>) -> JsResult<Self> {
        let object = self.raw_output(|result| unsafe { sys::napi_create_object(self.0, result) })?;
        self.define_all(object, fields, name)?;
        self.local(object, Some(Type::Object))
    }

    pub(super) fn define_all<'a>(
        self,
        object: sys::napi_value,
        fields: &[(&'a str, Value)],
        name: fn(&'a str) -> Key<'a>,
    ) -> JsResult<Self, ()> {
        for chunk in fields.chunks(24) {
            match chunk.len() {
                1..=6 => self.define_fields::<6>(object, chunk, name)?,
                7..=12 => self.define_fields::<12>(object, chunk, name)?,
                _ => self.define_fields::<24>(object, chunk, name)?,
            }
        }
        Ok(())
    }

    // Preserve member diagnostics and stop at the first throwing key.
    pub(super) fn named_slots<const N: usize>(
        self,
        target: &Value,
        keys: [&'static str; N],
    ) -> JsResult<Self, [Value; N]> {
        let object = self.raw(target)?;
        let mut values = std::array::from_fn(|_| Value::Undefined);
        for (slot, key) in values.iter_mut().zip(keys) {
            *slot = self.local(self.read_member(target, object, Key::Static(key))?, None)?;
        }
        Ok(values)
    }

    pub(super) fn set_property(
        self,
        target: sys::napi_value,
        key: Key<'_>,
        value: sys::napi_value,
    ) -> JsResult<Self, ()> {
        let key = self.key(key)?;
        self.check(unsafe { sys::napi_set_property(self.0, target, key, value) })
    }

    pub(super) fn property(self, target: sys::napi_value, key: Key<'_>) -> JsResult<Self, sys::napi_value> {
        if let [digit @ b'0'..=b'9'] = key.text().as_bytes() {
            let index = u32::from(digit - b'0');
            return self.raw_output(|result| unsafe { sys::napi_get_element(self.0, target, index, result) });
        }
        let key = self.key(key)?;
        self.raw_output(|result| unsafe { sys::napi_get_property(self.0, target, key, result) })
    }

    pub(super) fn with_args<T>(
        self,
        args: &[Value],
        call: impl FnOnce(&[sys::napi_value]) -> JsResult<Self, T>,
    ) -> JsResult<Self, T> {
        let mut stack = [ptr::null_mut(); 6];
        if let Some(raw) = stack.get_mut(..args.len()) {
            for (slot, value) in raw.iter_mut().zip(args) {
                *slot = self.raw(value)?;
            }
            return call(raw);
        }
        let raw = args
            .iter()
            .map(|value| self.raw(value))
            .collect::<JsResult<Self, Vec<_>>>()?;
        call(&raw)
    }

    pub(super) fn invoke_raw(
        self,
        function: sys::napi_value,
        receiver: sys::napi_value,
        args: &[Value],
    ) -> JsResult<Self> {
        self.with_args(args, |args| {
            self.output(|result| unsafe {
                sys::napi_call_function(self.0, receiver, function, args.len(), args.as_ptr(), result)
            })
        })
        .or_else(|error| {
            // Node-API rejects a non-function with a status code. Ask the
            // engine for the same TypeError as the WASM Reflect.apply path.
            if !matches!(error, super::JsError::Engine(_)) {
                return Err(error);
            }
            let target = self.local(function, None)?;
            if self.type_of(&target) == Type::Function {
                return Err(error);
            }
            let Some(apply) = self
                .member("Reflect", "apply")
                .filter(|f| self.type_of(f) == Type::Function)
            else {
                return Err(error);
            };
            self.invoke(&apply, &Value::Undefined, &[target, Value::Undefined, self.array(&[])?])
        })
    }

    fn call_raw(
        self,
        function: sys::napi_value,
        receiver: sys::napi_value,
        args: &[Value],
    ) -> JsResult<Self, sys::napi_value> {
        // The caller only uses this handle in its current Node-API scope.
        self.with_args(args, |args| {
            self.raw_output(|result| unsafe {
                sys::napi_call_function(self.0, receiver, function, args.len(), args.as_ptr(), result)
            })
        })
    }
}
