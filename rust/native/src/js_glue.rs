// Node-API values are valid inside the active JS callback's handle scope. Root
// retained values explicitly, and keep all roots and operations on that thread.
#![expect(
    unsafe_code,
    reason = "Node-API handle scopes and pending exceptions are managed in this adapter"
)]

pub mod bindings;
mod bytes;
#[cfg(any(feature = "companion-a2a", feature = "companion-mcp", feature = "companion-sandbox"))]
pub mod companion;
mod primordials;
mod property;
mod raw;
mod scope;
mod task;

use ai_agent_sdk_core::js_glue::{Entry, Js, JsResult, Type};
pub(super) use bytes::{inspect_f64_packet, push_sse_chunk};
use napi::{
    Env, JsValue,
    bindgen_prelude::{Error, Uint8ArraySlice, Unknown},
    sys,
};
use scope::Root;
use std::{ptr, rc::Rc};
pub(super) use task::{advance_task, advance_task_one, iterate_owned_task, run_owned_task};

#[derive(Clone)]
enum Value {
    Undefined,
    Null,
    Boolean(bool),
    Number(f64),
    Text(Rc<str>),
    Root(Rc<Root>),
}

enum JsError {
    Thrown(Value),
    Engine(Error),
}

impl From<Error> for JsError {
    fn from(error: Error) -> Self {
        Self::Engine(error)
    }
}

#[derive(Clone, Copy)]
struct Node(sys::napi_env);

impl Node {
    fn env(self) -> Env {
        Env::from_raw(self.0)
    }

    fn output(self, action: impl FnOnce(*mut sys::napi_value) -> sys::napi_status) -> JsResult<Self> {
        let raw = self.raw_output(action)?;
        self.root(unsafe { Unknown::from_raw_unchecked(self.0, raw) })
    }

    // V8 ToObject can throw on a nullish property receiver while Node-API
    // returns napi_object_expected. Drain the original exception even then,
    // so callers that catch the error can safely continue in this callback.
    fn exception_pending(self) -> bool {
        let mut pending = false;
        unsafe { sys::napi_is_exception_pending(self.0, &mut pending) == sys::Status::napi_ok && pending }
    }

    fn check(self, status: sys::napi_status) -> JsResult<Self, ()> {
        match status {
            sys::Status::napi_ok => Ok(()),
            _ if status == sys::Status::napi_pending_exception || self.exception_pending() => {
                let mut raw = ptr::null_mut();
                if unsafe { sys::napi_get_and_clear_last_exception(self.0, &mut raw) } != sys::Status::napi_ok {
                    return Err(Error::from_reason("Failed to extract JavaScript exception").into());
                }
                Err(JsError::Thrown(
                    self.root(unsafe { Unknown::from_raw_unchecked(self.0, raw) })?,
                ))
            }
            _ => Err(Error::new(napi::Status::from(status), "JavaScript handle operation failed").into()),
        }
    }

    fn returned(self, value: &Value) -> JsResult<Self, Unknown<'static>> {
        Ok(unsafe { Unknown::from_raw_unchecked(self.0, self.raw(value)?) })
    }
}

impl Js for Node {
    type Callback = ();
    type Value = Value;
    type Error = JsError;

    fn global(self) -> JsResult<Self> {
        self.root(self.env().get_global()?.to_unknown())
    }

    fn undefined(self) -> Value {
        Value::Undefined
    }
    fn null(self) -> Value {
        Value::Null
    }
    fn boolean(self, value: bool) -> Value {
        Value::Boolean(value)
    }
    fn number(self, value: f64) -> Value {
        Value::Number(value)
    }
    fn string(self, value: &str) -> Value {
        Value::Text(Rc::from(value))
    }

    fn freeze_object(self, value: Value) -> JsResult<Self> {
        if matches!(self.type_of(&value), Type::Object | Type::Function) {
            let raw = self.raw(&value)?;
            self.check(unsafe { sys::napi_object_freeze(self.0, raw) })?;
        }
        Ok(value)
    }

    fn object(self) -> JsResult<Self> {
        self.local(
            self.raw_output(|result| unsafe { sys::napi_create_object(self.0, result) })?,
            Some(Type::Object),
        )
    }

    fn array(self, values: &[Value]) -> JsResult<Self> {
        let array = self.local(
            self.raw_output(|result| unsafe { sys::napi_create_array_with_length(self.0, values.len(), result) })?,
            Some(Type::Object),
        )?;
        let raw = self.raw(&array)?;
        for (index, value) in values.iter().enumerate() {
            let index = u32::try_from(index).map_err(|_| Error::from_reason("Invalid JS array index"))?;
            let value = self.raw(value)?;
            self.check(unsafe { sys::napi_set_element(self.0, raw, index, value) })?;
        }
        Ok(array)
    }

    fn elements(self, array: &Value) -> JsResult<Self, Vec<Value>> {
        let array = self.raw(array)?;
        let mut length = 0;
        self.check(unsafe { sys::napi_get_array_length(self.0, array, &mut length) })?;
        (0..length)
            .map(|index| self.output(|result| unsafe { sys::napi_get_element(self.0, array, index, result) }))
            .collect()
    }

    fn own_bytes(self, bytes: Vec<u8>) -> JsResult<Self> {
        use napi::bindgen_prelude::{ToNapiValue, Uint8Array};
        self.root(Uint8Array::from(bytes).into_unknown(&self.env())?)
    }

    fn copy_bytes(self, value: &Value) -> JsResult<Self, Vec<u8>> {
        let view: Uint8ArraySlice<'_> = unsafe { self.returned(value)?.cast()? };
        Ok(view.to_vec())
    }

    fn copy_effect_bytes(self, value: &Value) -> JsResult<Self, Vec<u8>> {
        self.with_effect_bytes(value, <[u8]>::to_vec)
    }

    fn get_object_static(self, target: &Value, key: &'static str) -> JsResult<Self> {
        if let Some(value) = self.method(target, key) {
            return Ok(value);
        }
        self.local(self.property(self.raw(target)?, key)?, None)
    }

    fn get(self, target: &Value, key: &str) -> JsResult<Self> {
        if let Some(value) = self.method(target, key) {
            return Ok(value);
        }
        let target = self.property_receiver(target, self.raw(target)?)?;
        let value = self.property(target, key)?;
        self.root(unsafe { Unknown::from_raw_unchecked(self.0, value) })
    }

    fn call(self, target: &Value, key: &str, args: &[Value]) -> JsResult<Self> {
        if let Some(method) = self.method(target, key) {
            return self.invoke(&method, target, args);
        }
        // The current callback's handle scope already owns the temporary method.
        let receiver = self.raw(target)?;
        let object = self.property_receiver(target, receiver)?;
        let method = self.property(object, key)?;
        self.invoke_raw(method, receiver, args)
    }

    fn entry(self, name: &'static str, callback: Entry<Self>) -> JsResult<Self> {
        self.cached_entry(name, callback)
    }
    fn pending(self) -> JsResult<Self, Option<ai_agent_sdk_core::js_glue::Pending<Value>>> {
        self.deferred().map(Some)
    }

    fn packet_json(self, key: &'static str, value: Value) -> JsResult<Self> {
        self.codec(key, value)
    }

    fn observe_promise(self, value: Value, reactions: [Value; 2]) -> JsResult<Self, ()> {
        self.observe_raw_promise(value, &reactions)
    }

    fn utf8_bytes(self, value: &Value) -> Option<f64> {
        self.utf8_size(value)
    }

    fn global_value(self, key: &str) -> JsResult<Self> {
        if let Some(value) = self.builtin(key) {
            return Ok(value);
        }
        let global = self.raw_output(|result| unsafe { sys::napi_get_global(self.0, result) })?;
        let value = self.property(global, key)?;
        self.root(unsafe { Unknown::from_raw_unchecked(self.0, value) })
    }

    fn global_call(self, key: &str, args: &[Value]) -> JsResult<Self> {
        if let Some(function) = self.builtin(key) {
            return self.invoke(&function, &self.global()?, args);
        }
        let global = self.raw_output(|result| unsafe { sys::napi_get_global(self.0, result) })?;
        self.invoke_raw(self.property(global, key)?, global, args)
    }

    fn owns_slot(self, target: &Value, key: &'static str) -> JsResult<Self, bool> {
        let mut present = false;
        let target = self.raw(target)?;
        let key = self.env().create_string(key)?.value().value;
        self.check(unsafe { sys::napi_has_own_property(self.0, target, key, &mut present) })?;
        Ok(present)
    }

    fn has(self, target: &Value, key: &str) -> JsResult<Self, bool> {
        self.has_property(self.raw(target)?, key)
    }

    fn copy_defined(self, target: &Value, source: &Value, keys: &[&str]) -> JsResult<Self, ()> {
        self.copy_defined_properties(target, source, keys)
    }

    fn set(self, target: &Value, key: &str, value: &Value) -> JsResult<Self, ()> {
        self.set_property(self.raw(target)?, key, self.raw(value)?)
    }

    fn record(self, fields: &[(&str, Value)]) -> JsResult<Self> {
        self.make_record(fields)
    }

    fn invoke(self, function: &Value, receiver: &Value, args: &[Value]) -> JsResult<Self> {
        self.invoke_raw(self.raw(function)?, self.raw(receiver)?, args)
    }

    fn construct(self, function: &Value, args: &[Value]) -> JsResult<Self> {
        let function = self.raw(function)?;
        self.with_args(args, |args| {
            self.output(|result| unsafe { sys::napi_new_instance(self.0, function, args.len(), args.as_ptr(), result) })
        })
    }

    fn function(self, callback: impl Fn([Value; 3]) -> JsResult<Self> + 'static) -> JsResult<Self> {
        let env = self.env();
        let function = env.create_function_from_closure::<(), Unknown<'static>, _>("", move |ctx| {
            let (_, frame) = Self::enter(self.0);
            let invoke = || {
                callback([
                    self.callback_argument(&ctx, 0)?,
                    self.callback_argument(&ctx, 1)?,
                    self.callback_argument(&ctx, 2)?,
                ])
            };
            self.return_to_js(frame, invoke())
        })?;
        self.make_callback(function.to_unknown().raw())
    }

    fn weak_callback(self, value: &Value) -> JsResult<Self, ai_agent_sdk_core::js_glue::WeakCallback<Self>> {
        self.weak_function(value)
    }
    fn bind_slots(
        self,
        data: &Value,
        slots: &[Value],
        callback: impl Fn(Self, Value, &[Value]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self> {
        self.variadic_entry(data, slots, callback)
    }
    fn scoped_function(self, callback: impl Fn([Value; 3]) -> JsResult<Self> + 'static) -> JsResult<Self, (Value, ())> {
        Ok((self.function(callback)?, ()))
    }

    fn truthy(self, value: &Value) -> bool {
        match value {
            Value::Undefined | Value::Null => false,
            Value::Boolean(value) => *value,
            Value::Number(value) => *value != 0.0 && !value.is_nan(),
            Value::Text(value) => !value.is_empty(),
            Value::Root(root) if matches!(root.kind(), Type::Object | Type::Function) => true,
            Value::Root(root) if let Some(copy) = root.copied() => self.truthy(copy),
            Value::Root(_) => self
                .returned(value)
                .ok()
                .and_then(|value| JsValue::coerce_to_bool(&value).ok())
                .unwrap_or(false),
        }
    }

    fn function5(self, callback: impl Fn([Value; 5]) -> JsResult<Self> + 'static) -> JsResult<Self> {
        let env = self.env();
        let function = env.create_function_from_closure::<(), Unknown<'static>, _>("", move |ctx| {
            let (_, frame) = Self::enter(self.0);
            let invoke = || {
                callback([
                    self.callback_argument(&ctx, 0)?,
                    self.callback_argument(&ctx, 1)?,
                    self.callback_argument(&ctx, 2)?,
                    self.callback_argument(&ctx, 3)?,
                    self.callback_argument(&ctx, 4)?,
                ])
            };
            self.return_to_js(frame, invoke())
        })?;
        self.make_callback(function.to_unknown().raw())
    }

    fn equal(self, left: &Value, right: &Value) -> bool {
        self.strictly_equal(left, right)
    }

    fn type_of(self, value: &Value) -> Type {
        match value {
            Value::Undefined => Type::Undefined,
            Value::Null => Type::Null,
            Value::Boolean(_) => Type::Boolean,
            Value::Number(_) => Type::Number,
            Value::Text(_) => Type::String,
            Value::Root(root) => root.kind(),
        }
    }

    fn is_instance(self, value: &Value, constructor: &Value) -> JsResult<Self, bool> {
        let value = self.raw(value)?;
        let constructor = self.raw(constructor)?;
        let mut result = false;
        self.check(unsafe { sys::napi_instanceof(self.0, value, constructor, &mut result) })?;
        Ok(result)
    }

    fn text(self, value: &Value) -> Option<String> {
        match value {
            Value::Text(text) => Some(text.to_string()),
            Value::Root(root) if root.is_text() => match root.copied() {
                Some(Value::Text(text)) => Some(text.to_string()),
                _ => unsafe { self.returned(value).ok()?.cast().ok() },
            },
            _ => None,
        }
    }

    fn string_units(self, value: &Value) -> Option<f64> {
        self.utf16_units(value)
    }

    fn indexed(self, target: &Value, index: u32) -> JsResult<Self, Option<Value>> {
        self.indexed_value(target, index)
    }

    fn numeric(self, value: &Value) -> Option<f64> {
        match value {
            Value::Number(number) => Some(*number),
            Value::Root(root) => root.number(),
            _ => None,
        }
    }

    fn throw(self, value: Value) -> JsError {
        JsError::Thrown(value)
    }

    fn caught(self, error: JsError) -> JsResult<Self> {
        match error {
            JsError::Thrown(value) => Ok(value),
            JsError::Engine(error) => self.root(napi::JsError::from(error).into_unknown(self.env())),
        }
    }
}
