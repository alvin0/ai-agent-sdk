mod primordials;
use primordials::builtin;
#[cfg(feature = "sdk-runtime")]
mod property;
mod record;
#[cfg(feature = "sdk-runtime")]
use property::field;
use record::Value;
#[cfg(not(feature = "sdk-runtime"))]
fn field(key: &str) -> JsValue {
    JsValue::from_str(key)
}
use ai_agent_sdk_core::js_glue::{Entry, EntryCache, Js, JsResult, Type};
#[cfg(feature = "sdk-runtime")]
use ai_agent_sdk_core::js_glue::{agent_bridge, core_glue, provider_bridge, run_owned_task, run_task, sdk_bridge};
use js_sys::{Array, Object, Uint8Array};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};

// Use fixed-arity intrinsics to avoid argument arrays and observable .call reads.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = Object, js_name = create)]
    fn descriptor_object(prototype: &JsValue) -> Result<Object, JsValue>;

    // Ordinary JS indexing handles objects, functions, and boxed primitive
    // properties in one host operation. Keep exceptions in the caller's realm.
    type Receiver;
    #[wasm_bindgen(catch, method, structural, indexing_getter)]
    fn read_key(this: &Receiver, key: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, structural, indexing_getter)]
    fn read_index(this: &Receiver, index: u32) -> Result<JsValue, JsValue>;

}

thread_local! {
    static DIAGNOSTIC: RefCell<Option<Value>> = const { RefCell::new(None) };
    static ENTRIES: EntryCache<Value> = EntryCache::default();
    static PROPERTY_KEYS: RefCell<HashMap<&'static str, Rc<JsValue>>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
struct Web;

#[cfg(any(feature = "sdk-runtime", feature = "companion-a2a", feature = "companion-mcp"))]
pub(super) fn decode_task_completions(
    values: &JsValue,
) -> Result<Vec<ai_agent_sdk_core::io::bridge::EffectCompletion>, JsValue> {
    ai_agent_sdk_core::js_glue::decode_task_completions(Web, &values.clone().into())
}

#[cfg(any(feature = "sdk-runtime", feature = "companion-a2a", feature = "companion-mcp"))]
pub(super) fn decode_task_completion_header(
    header: f64,
    value: &JsValue,
) -> Result<(ai_agent_sdk_core::io::bridge::EffectCompletion, bool), JsValue> {
    ai_agent_sdk_core::js_glue::decode_task_completion_header(Web, header, &value.clone().into())
}

type Callback = dyn Fn(JsValue, JsValue, JsValue) -> Result<JsValue, JsValue>;

impl Web {
    fn property_key(key: &'static str) -> Rc<JsValue> {
        PROPERTY_KEYS
            .with_borrow_mut(|keys| Rc::clone(keys.entry(key).or_insert_with(|| Rc::new(JsValue::from_str(key)))))
    }

    fn set_property(self, target: &JsValue, key: &JsValue, value: &JsValue) -> JsResult<Self, ()> {
        if primordials::set(target, key, value)? {
            Ok(())
        } else {
            Err(self.error("TypeError", "Cannot set JavaScript property"))
        }
    }
}

impl Js for Web {
    const CALLBACK_TASKS_ONLY: bool = cfg!(all(feature = "companion-mcp", not(feature = "sdk-runtime")));
    type Value = Value;
    type Error = JsValue;
    type Callback = Closure<Callback>;

    fn member_diagnostic(self, install: Option<Value>) -> Option<Value> {
        DIAGNOSTIC.with(|slot| match install {
            Some(value) => slot.replace(Some(value)),
            None => slot.borrow().clone(),
        })
    }
    fn global(self) -> JsResult<Self> {
        Ok(JsValue::from(js_sys::global()).into())
    }
    fn entry(self, name: &'static str, callback: Entry<Self>) -> JsResult<Self> {
        ENTRIES.with(|entries| entries.get(self, name, callback))
    }
    fn global_value(self, key: &str) -> JsResult<Self> {
        primordials::global(key).map_or_else(|| self.get(&self.global()?, key), Ok)
    }
    fn packet_json(self, key: &'static str, value: Value) -> JsResult<Self> {
        builtin("JSON", key, &[&value]).map(Into::into)
    }
    fn iterator_key(self, asynchronous: bool) -> JsResult<Self> {
        self.get_static(
            &self.global_value("Symbol")?,
            if asynchronous { "asyncIterator" } else { "iterator" },
        )
    }
    fn global_call(self, key: &str, args: &[Value]) -> JsResult<Self> {
        let global = self.global()?;
        self.invoke(&self.global_value(key)?, &global, args)
    }
    fn descriptor(self, object: &Value, key: &Value) -> JsResult<Self> {
        builtin("Object", "getOwnPropertyDescriptor", &[object, key]).map(Into::into)
    }
    fn freeze_object(self, value: Value) -> JsResult<Self> {
        builtin("Object", "freeze", &[&value]).map(Into::into)
    }
    fn microtask(self, callback: &Value) -> JsResult<Self, ()> {
        self.invoke(
            &self.global_value("queueMicrotask")?,
            &self.global()?,
            std::slice::from_ref(callback),
        )
        .map(drop)
    }
    fn undefined(self) -> Value {
        JsValue::UNDEFINED.into()
    }
    fn null(self) -> Value {
        JsValue::NULL.into()
    }
    fn boolean(self, value: bool) -> Value {
        JsValue::from_bool(value).into()
    }
    fn number(self, value: f64) -> Value {
        JsValue::from_f64(value).into()
    }
    fn string(self, value: &str) -> Value {
        JsValue::from_str(value).into()
    }
    fn object(self) -> JsResult<Self> {
        primordials::object().map(Into::into)
    }
    fn array(self, values: &[Value]) -> JsResult<Self> {
        primordials::array(values).map(Into::into)
    }

    fn is_array(self, value: &Value) -> JsResult<Self, bool> {
        Ok(builtin("Array", "isArray", &[value])?.is_truthy())
    }

    fn elements(self, array: &Value) -> JsResult<Self, Vec<Value>> {
        let array: &Array = array.unchecked_ref();
        (0..array.length())
            .map(|index| array.unchecked_ref::<Receiver>().read_index(index).map(Into::into))
            .collect()
    }

    fn own_bytes(self, bytes: Vec<u8>) -> JsResult<Self> {
        Ok(JsValue::from(bytes).into())
    }

    fn copy_bytes(self, value: &Value) -> JsResult<Self, Vec<u8>> {
        value
            .dyn_ref::<Uint8Array>()
            .map(Uint8Array::to_vec)
            .ok_or_else(|| self.error("TypeError", "Expected a Uint8Array"))
    }

    fn get(self, target: &Value, key: &str) -> JsResult<Self> {
        if let Some(v) = target.member(key) {
            return Ok(v);
        }
        let target: &Receiver = target.unchecked_ref();
        if let [digit @ b'0'..=b'9'] = key.as_bytes() {
            return target.read_index(u32::from(digit - b'0')).map(Into::into);
        }
        target.read_key(&field(key)).map(Into::into)
    }

    fn get_static(self, target: &Value, key: &'static str) -> JsResult<Self> {
        if let Some(v) = target.member(key) {
            return Ok(v);
        }
        let target: &Receiver = target.unchecked_ref();
        if let [digit @ b'0'..=b'9'] = key.as_bytes() {
            return target.read_index(u32::from(digit - b'0')).map(Into::into);
        }
        target.read_key(&Self::property_key(key)).map(Into::into)
    }

    fn call_static(self, target: &Value, key: &'static str, args: &[Value]) -> JsResult<Self> {
        let method = self.get_static(target, key)?;
        self.invoke(&method, target, args)
    }

    fn observe_promise(self, value: Value, [fulfilled, rejected]: [Value; 2]) -> JsResult<Self, ()> {
        primordials::observe(&value, &fulfilled, &rejected)
    }

    fn is_undefined(self, value: &Value) -> bool {
        value.is_undefined()
    }

    fn nullish(self, value: &Value) -> bool {
        value.is_undefined() || value.is_null()
    }

    fn owns_slot(self, target: &Value, key: &'static str) -> JsResult<Self, bool> {
        Ok(builtin("Object", "hasOwn", &[target, &Self::property_key(key)])?.is_truthy())
    }

    fn has(self, target: &Value, key: &str) -> JsResult<Self, bool> {
        Ok(builtin("Reflect", "has", &[target, &self.string(key)])?.is_truthy())
    }

    fn set(self, target: &Value, key: &str, value: &Value) -> JsResult<Self, ()> {
        self.set_property(target, &field(key), value)
    }

    fn set_static(self, target: &Value, key: &'static str, value: &Value) -> JsResult<Self, ()> {
        self.set_property(target, &Self::property_key(key), value)
    }

    fn define(self, target: &Value, key: &str, value: &Value) -> JsResult<Self, ()> {
        primordials::define(target, &field(key), value)
    }
    #[cfg(feature = "sdk-runtime")]
    fn record(self, fields: &[(&str, Value)]) -> JsResult<Self> {
        self.dynamic_literal(fields)
    }
    fn record_static(self, fields: &[(&'static str, Value)]) -> JsResult<Self> {
        self.static_literal(fields)
    }

    fn bind_private(self, function: &Value, args: &[Value]) -> JsResult<Self> {
        primordials::bind(function, args).map(Into::into)
    }
    fn invoke(self, function: &Value, receiver: &Value, args: &[Value]) -> JsResult<Self> {
        primordials::invoke(function, receiver, args).map(Into::into)
    }

    fn construct(self, function: &Value, args: &[Value]) -> JsResult<Self> {
        primordials::construct(function, args).map(Into::into)
    }

    fn function(self, callback: impl Fn([Value; 3]) -> JsResult<Self> + 'static) -> JsResult<Self> {
        let callback: Box<Callback> = Box::new(move |a, b, c| callback([a, b, c].map(Into::into)).map(Value::raw));
        let value = Closure::wrap_assert_unwind_safe(callback).into_js_value();
        Ok(value.into())
    }

    fn scoped_function(
        self,
        callback: impl Fn([Value; 3]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self, (Value, Self::Callback)> {
        let callback: Box<Callback> = Box::new(move |a, b, c| callback([a, b, c].map(Into::into)).map(Value::raw));
        let owner = Closure::wrap_assert_unwind_safe(callback);
        Ok((owner.as_ref().clone().into(), owner))
    }

    fn truthy(self, value: &Value) -> bool {
        value.is_truthy()
    }

    fn function5(self, callback: impl Fn([Value; 5]) -> JsResult<Self> + 'static) -> JsResult<Self> {
        type Callback = dyn Fn(JsValue, JsValue, JsValue, JsValue, JsValue) -> Result<JsValue, JsValue>;
        let callback: Box<Callback> =
            Box::new(move |a, b, c, d, e| callback([a, b, c, d, e].map(Into::into)).map(Value::raw));
        let value = Closure::wrap_assert_unwind_safe(callback).into_js_value();
        Ok(value.into())
    }
    fn equal(self, left: &Value, right: &Value) -> bool {
        left.0 == right.0
    }

    fn type_of(self, value: &Value) -> Type {
        if value.is_undefined() {
            Type::Undefined
        } else if value.is_null() {
            Type::Null
        } else if value.is_object() {
            Type::Object
        } else if value.is_function() {
            Type::Function
        } else if value.as_bool().is_some() {
            Type::Boolean
        } else if value.as_f64().is_some() {
            Type::Number
        } else if value.is_string() {
            Type::String
        } else {
            Type::Other
        }
    }

    fn is_instance(self, value: &Value, constructor: &Value) -> JsResult<Self, bool> {
        self.instance_of(value, constructor)
    }

    fn text(self, value: &Value) -> Option<String> {
        value.as_string()
    }

    fn string_units(self, value: &Value) -> Option<f64> {
        value
            .is_string()
            .then(|| f64::from(value.unchecked_ref::<js_sys::JsString>().length()))
    }

    fn indexed(self, target: &Value, index: u32) -> JsResult<Self, Option<Value>> {
        if builtin("Reflect", "has", &[target, &JsValue::from(index)])?.is_truthy() {
            target
                .unchecked_ref::<Receiver>()
                .read_index(index)
                .map(|v| Some(v.into()))
        } else {
            Ok(None)
        }
    }
    fn numeric(self, value: &Value) -> Option<f64> {
        value.as_f64()
    }
    fn throw(self, value: Value) -> JsValue {
        value.raw()
    }
    fn caught(self, error: JsValue) -> JsResult<Self> {
        Ok(error.into())
    }
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = runJsRustTask, unchecked_return_type = "Promise<unknown>")]
pub fn run_js_rust_task(args: JsValue) -> Result<JsValue, JsValue> {
    run_task(Web, args.into()).map(Value::raw)
}

#[cfg(feature = "sdk-runtime")]
pub(super) fn run_owned_rust_task(
    args: JsValue,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> Result<JsValue, JsValue> {
    run_owned_task(Web, args.into(), task).map(Value::raw)
}

#[cfg(feature = "sdk-runtime")]
pub(super) fn iterate_owned_rust_task(
    args: JsValue,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::iterate_owned_task(Web, &args.into(), task).map(Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = providerHttpJsBridge)]
pub fn provider_http_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    provider_bridge(Web, method, args.into(), hooks.into()).map(Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = agentJsBridge)]
pub fn agent_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    agent_bridge(Web, method, args.into(), hooks.into()).map(Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = coreJsGlue)]
pub fn core_js_glue(method: &str, args: JsValue) -> Result<JsValue, JsValue> {
    core_glue(Web, method, args.into()).map(Value::raw)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = sdkJsGlue)]
pub fn sdk_js_glue(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    sdk_bridge(Web, method, args.into(), hooks.into()).map(Value::raw)
}

#[cfg(feature = "companion-mcp")]
#[wasm_bindgen(js_name = mcpJsBridge)]
pub fn mcp_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::mcp_bridge(Web, method, args.into(), hooks.into()).map(Value::raw)
}

#[cfg(feature = "companion-a2a")]
#[wasm_bindgen(js_name = a2aExecutorJs)]
pub fn a2a_executor_js(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::a2a_executor_bridge(Web, method, args.into(), hooks.into()).map(Value::raw)
}

#[cfg(feature = "companion-a2a")]
#[wasm_bindgen(js_name = a2aLinkJs)]
pub fn a2a_link_js(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::a2a_link_bridge(Web, method, args.into(), hooks.into()).map(Value::raw)
}

#[cfg(feature = "companion-sandbox")]
#[wasm_bindgen(js_name = sandboxJsBridge)]
pub fn sandbox_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::sandbox_bridge(Web, method, args.into(), hooks.into()).map(Value::raw)
}
