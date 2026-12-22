use super::{Js, JsResult, Node, Type, Value, ptr, sys};
use napi::{JsValue, bindgen_prelude::ToNapiValue};

use std::ffi::CStr;

fn named_key<'a>(key: &str, buffer: &'a mut [u8; 64]) -> Option<&'a CStr> {
    buffer.get_mut(..key.len())?.copy_from_slice(key.as_bytes());
    CStr::from_bytes_with_nul(buffer.get(..=key.len())?).ok()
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
        key: &str,
    ) -> JsResult<Self, sys::napi_value> {
        self.property_receiver(target, raw)
            .and_then(|object| self.property(object, key))
            .or_else(|error| {
                if self.nullish(target)
                    && let Some(diagnostic) = self.diagnostic(None)
                {
                    return self
                        .invoke(&diagnostic, &Value::Undefined, &[target.clone(), self.string(key)])
                        .and_then(|value| self.raw(&value));
                }
                Err(error)
            })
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

    pub(super) fn has_property(self, target: sys::napi_value, key: &str) -> JsResult<Self, bool> {
        let mut present = false;
        if let Some(key) = named_key(key, &mut [0; 64]) {
            self.check(unsafe { sys::napi_has_named_property(self.0, target, key.as_ptr(), &mut present) })?;
        } else {
            let key = self.env().create_string(key)?.value().value;
            self.check(unsafe { sys::napi_has_property(self.0, target, key, &mut present) })?;
        }
        Ok(present)
    }

    pub(super) fn copy_defined_properties(self, target: &Value, source: &Value, keys: &[&str]) -> JsResult<Self, ()> {
        if keys.is_empty() {
            return Ok(());
        }
        let target = self.raw(target)?;
        let raw = self.raw(source)?;
        for key in keys {
            let value = self.read_member(source, raw, key)?;
            let mut kind = sys::ValueType::napi_undefined;
            self.check(unsafe { sys::napi_typeof(self.0, value, &mut kind) })?;
            if kind != sys::ValueType::napi_undefined {
                // Preserve the second read on the defined branch, including getter effects.
                self.set_property(target, key, self.read_member(source, raw, key)?)?;
            }
        }
        Ok(())
    }

    // Only for new records. The descriptor array and its NUL-terminated
    // names stay on the stack until Node has consumed the entire batch.
    #[inline(never)]
    fn define_fields<const CAPACITY: usize>(
        self,
        object: sys::napi_value,
        fields: &[(&str, Value)],
    ) -> JsResult<Self, bool> {
        use sys::PropertyAttributes as attr;
        if fields.len() > CAPACITY {
            return Ok(false);
        }
        let mut names = [[0; 64]; CAPACITY];
        let mut properties = [sys::napi_property_descriptor {
            utf8name: ptr::null(),
            name: ptr::null_mut(),
            method: None,
            getter: None,
            setter: None,
            value: ptr::null_mut(),
            attributes: attr::writable | attr::enumerable | attr::configurable,
            data: ptr::null_mut(),
        }; CAPACITY];
        for (((key, value), buffer), property) in fields.iter().zip(&mut names).zip(&mut properties) {
            let Some(name) = named_key(key, buffer) else {
                return Ok(false);
            };
            if *key == "__proto__" {
                return Ok(false);
            }
            if let Some(key) = self.cached_key(key)? {
                property.name = key;
            } else {
                property.utf8name = name.as_ptr();
            }
            property.value = self.raw(value)?;
        }
        self.check(unsafe { sys::napi_define_properties(self.0, object, fields.len(), properties.as_ptr()) })?;
        Ok(true)
    }

    pub(super) fn make_record(self, fields: &[(&str, Value)]) -> JsResult<Self> {
        let object = self.raw_output(|result| unsafe { sys::napi_create_object(self.0, result) })?;
        let defined = match fields.len() {
            2..=6 => self.define_fields::<6>(object, fields)?,
            7..=12 => self.define_fields::<12>(object, fields)?,
            13..=24 => self.define_fields::<24>(object, fields)?,
            _ => false,
        };
        if defined {
            return self.local(object, Some(Type::Object));
        }
        for (key, value) in fields {
            self.set_property(object, key, self.raw(value)?)?;
        }
        self.local(object, Some(Type::Object))
    }

    // Private slots are usually touched once per callback. Resolve their names
    // directly instead of fetching a key handle out of the per-env JS array.
    pub(super) fn named_slots<const N: usize>(self, target: &Value, keys: [&str; N]) -> JsResult<Self, [Value; N]> {
        let object = self.raw(target)?;
        let mut values = std::array::from_fn(|_| Value::Undefined);
        let mut buffer = [0; 64];
        for (slot, key) in values.iter_mut().zip(keys) {
            buffer.fill(0);
            let raw = if let Some(name) = named_key(key, &mut buffer) {
                self.raw_output(|out| unsafe { sys::napi_get_named_property(self.0, object, name.as_ptr(), out) })?
            } else {
                self.property(object, key)?
            };
            *slot = self.local(raw, None)?;
        }
        Ok(values)
    }

    pub(super) fn write_named_slot(self, target: &Value, key: &str, value: &Value) -> JsResult<Self, ()> {
        let (receiver, value) = (self.raw(target)?, self.raw(value)?);
        if let Some(key) = named_key(key, &mut [0; 64]) {
            return self.check(unsafe { sys::napi_set_named_property(self.0, receiver, key.as_ptr(), value) });
        }
        self.set_property(receiver, key, value)
    }

    pub(super) fn set_property(self, target: sys::napi_value, key: &str, value: sys::napi_value) -> JsResult<Self, ()> {
        if let Some(key) = self.cached_key(key)? {
            return self.check(unsafe { sys::napi_set_property(self.0, target, key, value) });
        }
        if let Some(key) = named_key(key, &mut [0; 64]) {
            return self.check(unsafe { sys::napi_set_named_property(self.0, target, key.as_ptr(), value) });
        }
        let key = self.env().create_string(key)?.value().value;
        self.check(unsafe { sys::napi_set_property(self.0, target, key, value) })
    }

    pub(super) fn property(self, target: sys::napi_value, key: &str) -> JsResult<Self, sys::napi_value> {
        if let [digit @ b'0'..=b'9'] = key.as_bytes() {
            let index = u32::from(digit - b'0');
            return self.raw_output(|result| unsafe { sys::napi_get_element(self.0, target, index, result) });
        }
        if let Some(key) = self.cached_key(key)? {
            return self.raw_output(|result| unsafe { sys::napi_get_property(self.0, target, key, result) });
        }
        if let Some(key) = named_key(key, &mut [0; 64]) {
            return self
                .raw_output(|result| unsafe { sys::napi_get_named_property(self.0, target, key.as_ptr(), result) });
        }
        let key = self.env().create_string(key)?.value().value;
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
