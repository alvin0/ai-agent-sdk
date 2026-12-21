use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    // wasm-bindgen decodes the borrowed externref slice in one import.
    // Values remain valid for the entire synchronous Reflect.apply.
    #[wasm_bindgen(catch, js_namespace = Reflect, js_name = apply)]
    pub(super) fn apply(function: &JsValue, receiver: &JsValue, args: &[JsValue]) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=JSON,js_name=parse)]
    pub(super) fn parse(value: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=JSON,js_name=stringify)]
    pub(super) fn stringify(value: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=Object,js_name=freeze)]
    pub(super) fn freeze(value: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=Object,js_name=getOwnPropertyDescriptor)]
    pub(super) fn descriptor(value: &JsValue, key: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_name=queueMicrotask)]
    pub(super) fn queue(callback: &JsValue) -> Result<(), JsValue>;
    #[wasm_bindgen(catch, js_namespace = ["Function", "prototype", "call"], js_name = call)]
    pub(super) fn invoke_0(function: &JsValue, receiver: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = ["Function", "prototype", "call"], js_name = call)]
    pub(super) fn invoke_1(function: &JsValue, receiver: &JsValue, a: &JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = ["Function", "prototype", "call"], js_name = call)]
    pub(super) fn invoke_2(
        function: &JsValue,
        receiver: &JsValue,
        a: &JsValue,
        b: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = ["Function", "prototype", "call"], js_name = call)]
    pub(super) fn invoke_3(
        function: &JsValue,
        receiver: &JsValue,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch, js_namespace = ["Function", "prototype", "call"], js_name = call)]
    pub(super) fn invoke_4(
        function: &JsValue,
        receiver: &JsValue,
        a: &JsValue,
        b: &JsValue,
        c: &JsValue,
        d: &JsValue,
    ) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(thread_local_v2,js_name=JSON)]
    static JSON: JsValue;
    #[wasm_bindgen(thread_local_v2,js_name=Array)]
    static ARRAY: JsValue;
    #[wasm_bindgen(thread_local_v2,js_name=Object)]
    static OBJECT: JsValue;
    #[wasm_bindgen(thread_local_v2,js_name=Promise)]
    static PROMISE: JsValue;
    #[wasm_bindgen(thread_local_v2,js_name=Symbol)]
    static SYMBOL: JsValue;
    #[wasm_bindgen(thread_local_v2,js_name=Reflect)]
    static REFLECT: JsValue;
}

pub(super) fn global(key: &str) -> Option<JsValue> {
    let reference = match key {
        "JSON" => &JSON,
        "Array" => &ARRAY,
        "Object" => &OBJECT,
        "Promise" => &PROMISE,
        "Symbol" => &SYMBOL,
        "Reflect" => &REFLECT,
        _ => return None,
    };
    Some(reference.with(Clone::clone))
}

pub(super) fn invoke(function: &JsValue, receiver: &JsValue, args: &[JsValue]) -> Result<JsValue, JsValue> {
    let apply = || apply(function, receiver, args);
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
