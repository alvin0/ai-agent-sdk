use ai_agent_sdk_core::sandbox;
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(pairJson: string) => number")]
    pub type PathComparator;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn compare(reader: &PathComparator, receiver: &JsValue, pair: &str) -> Result<i32, JsValue>;

    #[wasm_bindgen(typescript_type = "(selector: number) => number")]
    pub type ResourceReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn read(reader: &ResourceReader, receiver: &JsValue, selector: u32) -> Result<f64, JsValue>;
}

#[wasm_bindgen(js_name = sandboxCall)]
pub fn sandbox_call(operation: &str, input: &str, compare: &PathComparator) -> Result<String, JsValue> {
    let mut failure = None;
    let result = sandbox::call(operation, input, |pair| {
        if failure.is_none() {
            match compare.compare(&JsValue::UNDEFINED, pair) {
                Ok(result) => return result.cmp(&0),
                Err(error) => failure = Some(error),
            }
        }
        std::cmp::Ordering::Equal
    });
    failure.map_or(Ok(result), Err)
}

#[wasm_bindgen(js_name = sandboxResources)]
pub fn sandbox_resources(any: bool, read: &ResourceReader) -> Result<u32, JsValue> {
    sandbox::decide_resources(any, |selector| read.read(&JsValue::UNDEFINED, selector))
}

#[wasm_bindgen(js_name = sandboxModeRank)]
pub fn sandbox_mode_rank(mode: &str) -> i32 {
    sandbox::mode_rank(mode)
}

#[wasm_bindgen(js_name = sandboxPolicyIndex)]
pub fn sandbox_policy_index(root: String, selectors: i32) -> u32 {
    sandbox::scalar_choice(&root, selectors)
}
