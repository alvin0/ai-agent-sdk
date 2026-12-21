mod primordials;
#[cfg(feature = "sdk-runtime")]
mod property;
#[cfg(feature = "sdk-runtime")]
use property::field;
#[cfg(not(feature = "sdk-runtime"))]
fn field(key: &str) -> JsValue {
    JsValue::from_str(key)
}
use ai_agent_sdk_core::js_glue::{Entry, EntryCache, Js, JsResult, Type};
#[cfg(feature = "sdk-runtime")]
use ai_agent_sdk_core::js_glue::{agent_bridge, core_glue, provider_bridge, run_owned_task, run_task, sdk_bridge};
use js_sys::{Array, Function, Object, Reflect, Symbol, Uint8Array};
use primordials::{invoke_0, invoke_1, invoke_2, invoke_3, invoke_4};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};

// Use fixed-arity intrinsics to avoid argument arrays and observable .call reads.
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = Object, js_name = hasOwn)]
    fn owns_slot(target: &JsValue, key: &JsValue) -> Result<bool, JsValue>;

    // Ordinary JS indexing handles objects, functions, and boxed primitive
    // properties in one host operation. Keep exceptions in the caller's realm.
    type Receiver;
    #[wasm_bindgen(catch, method, structural, indexing_getter)]
    fn read_key(this: &Receiver, key: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, structural, indexing_getter)]
    fn read_index(this: &Receiver, index: u32) -> Result<JsValue, JsValue>;

    type BindTarget;
    #[wasm_bindgen(catch, method, js_name = bind)]
    fn bind_one(this: &BindTarget, receiver: &JsValue, a: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, method, js_name = bind)]
    fn bind_two(this: &BindTarget, receiver: &JsValue, a: &JsValue, b: &JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = Promise, js_name = resolve)]
    fn resolve_for_observation(value: &JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(catch, js_namespace = ["Promise", "prototype", "then"], js_name = call)]
    fn attach_reactions(this: &JsValue, fulfilled: &JsValue, rejected: &JsValue) -> Result<(), JsValue>;

}

thread_local! {
    static ENTRIES: EntryCache<JsValue> = EntryCache::default();
    static PROPERTY_KEYS: RefCell<HashMap<&'static str, Rc<JsValue>>> = RefCell::new(HashMap::new());
}

#[derive(Clone, Copy)]
struct Web;

#[cfg(any(feature = "sdk-runtime", feature = "companion-a2a", feature = "companion-mcp"))]
pub(super) fn decode_task_completions(
    values: &JsValue,
) -> Result<Vec<ai_agent_sdk_core::io::bridge::EffectCompletion>, JsValue> {
    ai_agent_sdk_core::js_glue::decode_task_completions(Web, values)
}

#[cfg(any(feature = "sdk-runtime", feature = "companion-a2a", feature = "companion-mcp"))]
pub(super) fn decode_task_completion_header(
    header: f64,
    value: &JsValue,
) -> Result<(ai_agent_sdk_core::io::bridge::EffectCompletion, bool), JsValue> {
    ai_agent_sdk_core::js_glue::decode_task_completion_header(Web, header, value)
}

type Callback = dyn Fn(JsValue, JsValue, JsValue) -> Result<JsValue, JsValue>;

impl Web {
    fn property_key(key: &'static str) -> Rc<JsValue> {
        PROPERTY_KEYS
            .with_borrow_mut(|keys| Rc::clone(keys.entry(key).or_insert_with(|| Rc::new(JsValue::from_str(key)))))
    }

    fn set_property(self, target: &JsValue, key: &JsValue, value: &JsValue) -> JsResult<Self, ()> {
        if Reflect::set(target, key, value)? {
            Ok(())
        } else {
            Err(self.error("TypeError", "Cannot set JavaScript property"))
        }
    }
}

impl Js for Web {
    const CALLBACK_TASKS_ONLY: bool = cfg!(all(feature = "companion-mcp", not(feature = "sdk-runtime")));
    type Value = JsValue;
    type Error = JsValue;
    type Callback = Closure<Callback>;

    fn global(self) -> JsResult<Self> {
        Ok(js_sys::global().into())
    }
    fn entry(self, name: &'static str, callback: Entry<Self>) -> JsResult<Self> {
        ENTRIES.with(|entries| entries.get(self, name, callback))
    }
    fn global_value(self, key: &str) -> JsResult<Self> {
        primordials::global(key).map_or_else(|| self.get(&self.global()?, key), Ok)
    }
    fn packet_json(self, key: &'static str, value: JsValue) -> JsResult<Self> {
        match key {
            "parse" => primordials::parse(&value),
            _ => primordials::stringify(&value),
        }
    }
    fn iterator_key(self, asynchronous: bool) -> JsResult<Self> {
        Ok(if asynchronous {
            Symbol::async_iterator()
        } else {
            Symbol::iterator()
        }
        .into())
    }
    fn descriptor(self, object: &JsValue, key: &JsValue) -> JsResult<Self> {
        primordials::descriptor(object, key)
    }
    fn freeze_object(self, value: JsValue) -> JsResult<Self> {
        primordials::freeze(&value)
    }
    fn microtask(self, callback: &JsValue) -> JsResult<Self, ()> {
        primordials::queue(callback)
    }
    fn undefined(self) -> JsValue {
        JsValue::UNDEFINED
    }
    fn null(self) -> JsValue {
        JsValue::NULL
    }
    fn boolean(self, value: bool) -> JsValue {
        JsValue::from_bool(value)
    }
    fn number(self, value: f64) -> JsValue {
        JsValue::from_f64(value)
    }
    fn string(self, value: &str) -> JsValue {
        JsValue::from_str(value)
    }
    fn object(self) -> JsResult<Self> {
        Ok(Object::new().into())
    }
    fn array(self, values: &[JsValue]) -> JsResult<Self> {
        Ok(values.iter().collect::<Array>().into())
    }

    fn is_array(self, value: &JsValue) -> JsResult<Self, bool> {
        Ok(Array::is_array(value))
    }

    fn elements(self, array: &JsValue) -> JsResult<Self, Vec<JsValue>> {
        let array: &Array = array.unchecked_ref();
        (0..array.length())
            .map(|index| Reflect::get_u32(array, index))
            .collect()
    }

    fn own_bytes(self, bytes: Vec<u8>) -> JsResult<Self> {
        Ok(JsValue::from(bytes))
    }

    fn copy_bytes(self, value: &JsValue) -> JsResult<Self, Vec<u8>> {
        value
            .dyn_ref::<Uint8Array>()
            .map(Uint8Array::to_vec)
            .ok_or_else(|| self.error("TypeError", "Expected a Uint8Array"))
    }

    fn get(self, target: &JsValue, key: &str) -> JsResult<Self> {
        let target: &Receiver = target.unchecked_ref();
        if let [digit @ b'0'..=b'9'] = key.as_bytes() {
            return target.read_index(u32::from(digit - b'0'));
        }
        target.read_key(&field(key))
    }

    fn get_static(self, target: &JsValue, key: &'static str) -> JsResult<Self> {
        let target: &Receiver = target.unchecked_ref();
        if let [digit @ b'0'..=b'9'] = key.as_bytes() {
            return target.read_index(u32::from(digit - b'0'));
        }
        target.read_key(&Self::property_key(key))
    }

    fn call_static(self, target: &JsValue, key: &'static str, args: &[JsValue]) -> JsResult<Self> {
        if key == "bind" {
            match args {
                [receiver, a] => return target.unchecked_ref::<BindTarget>().bind_one(receiver, a),
                [receiver, a, b] => return target.unchecked_ref::<BindTarget>().bind_two(receiver, a, b),
                _ => {}
            }
        }
        self.invoke(&self.get_static(target, key)?, target, args)
    }

    fn observe_promise(self, value: JsValue, [fulfilled, rejected]: [JsValue; 2]) -> JsResult<Self, ()> {
        attach_reactions(&resolve_for_observation(&value)?, &fulfilled, &rejected)
    }

    fn is_undefined(self, value: &JsValue) -> bool {
        value.is_undefined()
    }

    fn nullish(self, value: &JsValue) -> bool {
        value.is_undefined() || value.is_null()
    }

    fn owns_slot(self, target: &JsValue, key: &'static str) -> JsResult<Self, bool> {
        owns_slot(target, &Self::property_key(key))
    }

    fn has(self, target: &JsValue, key: &str) -> JsResult<Self, bool> {
        Reflect::has(target, &self.string(key))
    }

    fn set(self, target: &JsValue, key: &str, value: &JsValue) -> JsResult<Self, ()> {
        self.set_property(target, &field(key), value)
    }

    fn set_static(self, target: &JsValue, key: &'static str, value: &JsValue) -> JsResult<Self, ()> {
        self.set_property(target, &Self::property_key(key), value)
    }

    fn record_static(self, fields: &[(&'static str, JsValue)]) -> JsResult<Self> {
        let object = self.object()?;
        for (key, value) in fields {
            self.set_static(&object, key, value)?;
        }
        Ok(object)
    }

    fn invoke(self, function: &JsValue, receiver: &JsValue, args: &[JsValue]) -> JsResult<Self> {
        let apply = || primordials::apply(function, receiver, args);
        let result = match args {
            [] => invoke_0(function, receiver),
            [a] => invoke_1(function, receiver, a),
            [a, b] => invoke_2(function, receiver, a, b),
            [a, b, c] => invoke_3(function, receiver, a, b, c),
            [a, b, c, d] => invoke_4(function, receiver, a, b, c, d),
            _ => return apply(),
        };
        if result.is_err() && !function.is_function() {
            // Keep the usual Reflect.apply diagnostic for a non-callable value.
            return apply();
        }
        result
    }

    fn construct(self, function: &JsValue, args: &[JsValue]) -> JsResult<Self> {
        Reflect::construct(function.unchecked_ref::<Function>(), &args.iter().collect())
    }

    fn function(self, callback: impl Fn([JsValue; 3]) -> JsResult<Self> + 'static) -> JsResult<Self> {
        let callback: Box<Callback> = Box::new(move |a, b, c| callback([a, b, c]));
        Ok(Closure::wrap_assert_unwind_safe(callback).into_js_value())
    }

    fn scoped_function(
        self,
        callback: impl Fn([JsValue; 3]) -> JsResult<Self> + 'static,
    ) -> JsResult<Self, (JsValue, Self::Callback)> {
        let callback: Box<Callback> = Box::new(move |a, b, c| callback([a, b, c]));
        let owner = Closure::wrap_assert_unwind_safe(callback);
        Ok((owner.as_ref().clone(), owner))
    }

    fn truthy(self, value: &JsValue) -> bool {
        value.is_truthy()
    }

    fn function5(self, callback: impl Fn([JsValue; 5]) -> JsResult<Self> + 'static) -> JsResult<Self> {
        type Callback = dyn Fn(JsValue, JsValue, JsValue, JsValue, JsValue) -> Result<JsValue, JsValue>;
        let callback: Box<Callback> = Box::new(move |a, b, c, d, e| callback([a, b, c, d, e]));
        Ok(Closure::wrap_assert_unwind_safe(callback).into_js_value())
    }
    fn equal(self, left: &JsValue, right: &JsValue) -> bool {
        left == right
    }

    fn type_of(self, value: &JsValue) -> Type {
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

    fn is_instance(self, value: &JsValue, constructor: &JsValue) -> JsResult<Self, bool> {
        let function = Reflect::get(constructor, Symbol::has_instance().as_ref())?;
        Ok(self.truthy(&self.invoke(&function, constructor, std::slice::from_ref(value))?))
    }

    fn text(self, value: &JsValue) -> Option<String> {
        value.as_string()
    }

    fn string_units(self, value: &JsValue) -> Option<f64> {
        value
            .is_string()
            .then(|| f64::from(value.unchecked_ref::<js_sys::JsString>().length()))
    }

    fn indexed(self, target: &JsValue, index: u32) -> JsResult<Self, Option<JsValue>> {
        if Reflect::has(target, &JsValue::from(index))? {
            Reflect::get_u32(target, index).map(Some)
        } else {
            Ok(None)
        }
    }
    fn numeric(self, value: &JsValue) -> Option<f64> {
        value.as_f64()
    }
    fn throw(self, value: JsValue) -> JsValue {
        value
    }
    fn caught(self, error: JsValue) -> JsResult<Self> {
        Ok(error)
    }
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = runJsRustTask, unchecked_return_type = "Promise<unknown>")]
pub fn run_js_rust_task(args: JsValue) -> Result<JsValue, JsValue> {
    run_task(Web, args)
}

#[cfg(feature = "sdk-runtime")]
pub(super) fn run_owned_rust_task(
    args: JsValue,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> Result<JsValue, JsValue> {
    run_owned_task(Web, args, task)
}

#[cfg(feature = "sdk-runtime")]
pub(super) fn iterate_owned_rust_task(
    args: JsValue,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::iterate_owned_task(Web, &args, task)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = providerHttpJsBridge)]
pub fn provider_http_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    provider_bridge(Web, method, args, hooks)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = agentJsBridge)]
pub fn agent_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    agent_bridge(Web, method, args, hooks)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = coreJsGlue)]
pub fn core_js_glue(method: &str, args: JsValue) -> Result<JsValue, JsValue> {
    core_glue(Web, method, args)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = sdkJsGlue)]
pub fn sdk_js_glue(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    sdk_bridge(Web, method, args, hooks)
}

#[cfg(feature = "companion-mcp")]
#[wasm_bindgen(js_name = mcpJsBridge)]
pub fn mcp_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::mcp_bridge(Web, method, args, hooks)
}

#[cfg(feature = "companion-a2a")]
#[wasm_bindgen(js_name = a2aExecutorJs)]
pub fn a2a_executor_js(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::a2a_executor_bridge(Web, method, args, hooks)
}

#[cfg(feature = "companion-a2a")]
#[wasm_bindgen(js_name = a2aLinkJs)]
pub fn a2a_link_js(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::a2a_link_bridge(Web, method, args, hooks)
}

#[cfg(feature = "companion-sandbox")]
#[wasm_bindgen(js_name = sandboxJsBridge)]
pub fn sandbox_js_bridge(method: &str, args: JsValue, hooks: JsValue) -> Result<JsValue, JsValue> {
    ai_agent_sdk_core::js_glue::sandbox_bridge(Web, method, args, hooks)
}
