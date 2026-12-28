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
mod copy;
mod frames;
pub(crate) mod node;
mod primordials;
mod property;
mod raw;
mod scope;
mod task;

use ai_agent_sdk_core::js_glue::{Js, JsResult, SharedKey, Type};
pub(super) use bytes::{body_bytes, inspect_f64_packet, push_sse_chunk};
use napi::{
    JsValue,
    bindgen_prelude::{Error, Uint8ArraySlice, Unknown},
    sys,
};
use property::Key;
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

impl Js for Node {
    type Callback = scope::Scoped;
    type Value = Value;
    type Error = JsError;
    fn model_body(self, feed: ai_agent_sdk_core::provider_http::Feed) -> JsResult<Self> {
        bytes::body(self, feed)
    }
    fn global(self) -> JsResult<Self> {
        self.root(self.env().get_global()?.to_unknown())
    }
    fn nested<T>(self, work: impl FnOnce() -> T) -> T {
        let (_, _frame) = Self::enter(self.0);
        work()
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
        self.give_bytes(bytes)
    }

    fn copy_bytes(self, value: &Value) -> JsResult<Self, Vec<u8>> {
        let view: Uint8ArraySlice<'_> = unsafe { self.returned(value)?.cast()? };
        Ok(view.to_vec())
    }

    fn copy_effect_bytes(self, value: &Value) -> JsResult<Self, Vec<u8>> {
        self.with_effect_bytes(value, <[u8]>::to_vec)
    }

    fn member_diagnostic(self, install: Option<Value>) -> Option<Value> {
        self.diagnostic(install)
    }

    fn get_static(self, target: &Value, key: &'static str) -> JsResult<Self> {
        self.read(target, Key::Static(key))
    }
    fn set_static(self, target: &Value, key: &'static str, value: &Value) -> JsResult<Self, ()> {
        self.set_property(self.raw(target)?, Key::Static(key), self.raw(value)?)
    }
    fn call_static(self, target: &Value, key: &'static str, args: &[Value]) -> JsResult<Self> {
        self.call_member(target, Key::Static(key), args)
    }
    fn record_static(self, fields: &[(&'static str, Value)]) -> JsResult<Self> {
        self.make_record(fields, Key::Static)
    }

    fn read_slots<const N: usize>(self, object: &Value, keys: [&'static str; N]) -> JsResult<Self, [Value; N]> {
        self.named_slots(object, keys)
    }
    fn get(self, target: &Value, key: &str) -> JsResult<Self> {
        self.read(target, Key::Text(key))
    }

    fn call(self, target: &Value, key: &str, args: &[Value]) -> JsResult<Self> {
        self.call_member(target, Key::Text(key), args)
    }

    fn shared(self, key: SharedKey, build: impl FnOnce() -> JsResult<Self>) -> JsResult<Self> {
        self.shared_function(key, build)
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

    fn global_value(self, key: &'static str) -> JsResult<Self> {
        if let Some(value) = self.builtin(key) {
            return Ok(value);
        }
        let global = self.raw_output(|result| unsafe { sys::napi_get_global(self.0, result) })?;
        let value = self.property(global, Key::Static(key))?;
        self.root(unsafe { Unknown::from_raw_unchecked(self.0, value) })
    }

    fn global_call(self, key: &'static str, args: &[Value]) -> JsResult<Self> {
        if let Some(function) = self.builtin(key) {
            return self.invoke(&function, &self.global()?, args);
        }
        let global = self.raw_output(|result| unsafe { sys::napi_get_global(self.0, result) })?;
        self.invoke_raw(self.property(global, Key::Static(key))?, global, args)
    }

    fn owns_slot(self, target: &Value, key: &'static str) -> JsResult<Self, bool> {
        let mut present = false;
        let target = self.raw(target)?;
        let key = self.key(Key::Static(key))?;
        self.check(unsafe { sys::napi_has_own_property(self.0, target, key, &mut present) })?;
        Ok(present)
    }

    fn has(self, target: &Value, key: &str) -> JsResult<Self, bool> {
        self.has_property(self.raw(target)?, Key::Text(key))
    }

    fn set(self, target: &Value, key: &str, value: &Value) -> JsResult<Self, ()> {
        self.set_property(self.raw(target)?, Key::Text(key), self.raw(value)?)
    }

    fn define(self, target: &Value, key: &str, value: &Value) -> JsResult<Self, ()> {
        // Arbitrary targets can reject a property (including through a proxy).
        // Let V8 produce the exception once, without retrying a trap.
        let object = self.global_value("Object")?;
        let descriptor = self.call_static(&object, "create", &[self.null()])?;
        self.define_fields::<4>(
            self.raw(&descriptor)?,
            &[
                ("value", value.clone()),
                ("enumerable", self.boolean(true)),
                ("writable", self.boolean(true)),
                ("configurable", self.boolean(true)),
            ],
            Key::Static,
        )?;
        self.call_static(
            &object,
            "defineProperty",
            &[target.clone(), self.string(key), descriptor],
        )
        .map(drop)
    }

    fn record(self, fields: &[(&str, Value)]) -> JsResult<Self> {
        self.make_record(fields, Key::Text)
    }

    fn extend(self, target: &Value, fields: &[(&'static str, Value)]) -> JsResult<Self, ()> {
        self.define_all(self.raw(target)?, fields, Key::Static)
    }

    fn spread(self, target: &Value, source: Value) -> JsResult<Self, ()> {
        self.copy_fields(target, source)
    }

    fn bind_private(self, function: &Value, args: &[Value]) -> JsResult<Self> {
        let bind = self
            .member("Function.prototype", "bind")
            .ok_or_else(|| self.error("Error", "Missing JS intrinsic"))?;
        self.invoke(&bind, function, args)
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
    fn variadic_target(self, callback: impl Fn(Self, Value, &[Value]) -> JsResult<Self> + 'static) -> JsResult<Self> {
        self.variadic_function(callback)
    }
    fn bind_variadic(self, target: &Value, data: &Value, slots: &[Value]) -> JsResult<Self> {
        let mut args = Vec::with_capacity(2 + slots.len());
        args.extend([Value::Undefined, data.clone()]);
        args.extend_from_slice(slots);
        self.bind_private(target, &args)
    }
    fn scoped_function(
        self,
        callback: impl Fn([Value; 3]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self, (Value, Self::Callback)> {
        scope::scoped_function(self, Rc::new(callback))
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
