//! Copy typed arrays inside Node before borrowing any input storage in Rust.
use super::{Node, Value};
use ai_agent_sdk_core::js_glue::{Js, JsResult};
use napi::{
    Env, JsValue,
    bindgen_prelude::{Float64ArraySlice, Uint8ArraySlice, Unknown},
    sys,
};
use std::ptr;

pub(crate) fn push_sse_chunk(
    env: Env,
    source: Uint8ArraySlice<'_>,
    push: impl FnOnce(&[u8]) -> napi::Result<Vec<u8>>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || {
        let source = js.root(source.to_unknown())?;
        let output = js.with_effect_bytes(&source, push)??;
        js.give_bytes(output)
    };
    js.return_to_js(frame, run())
}

pub(crate) fn inspect_f64_packet(
    env: Env,
    source: Float64ArraySlice<'_>,
    inspect: impl FnOnce(&[u8]) -> Option<u32>,
) -> napi::Result<Unknown<'static>> {
    use napi::bindgen_prelude::ToNapiValue;

    let (js, frame) = Node::enter(env.raw());
    let run = || {
        let source = js.root(source.to_unknown())?;
        let output = js.with_typed_bytes(&source, TypedCopy::Float64, inspect)?;
        js.root(output.into_unknown(&env)?)
    };
    js.return_to_js(frame, run())
}

pub(super) fn body(js: Node, feed: ai_agent_sdk_core::provider_http::Feed) -> JsResult<Node> {
    use napi::bindgen_prelude::JavaScriptClassExt;
    let env = js.env();
    js.root(crate::run_engine::ModelBody(feed).into_instance(&env)?.to_unknown())
}

pub(crate) fn body_bytes(source: Unknown<'_>) -> napi::Result<Vec<u8>> {
    let (js, _frame) = Node::enter(source.value().env);
    js.root(source)
        .and_then(|value| js.copy_effect_bytes(&value))
        .map_err(|_| napi::Error::from_reason("Invalid body bytes"))
}

enum TypedCopy {
    Bytes,
    Float64,
}

impl TypedCopy {
    const fn layout(self) -> (sys::napi_typedarray_type, usize) {
        match self {
            Self::Bytes => (sys::TypedarrayType::uint8_array, 1),
            Self::Float64 => (sys::TypedarrayType::float64_array, size_of::<f64>()),
        }
    }
}

/// The engine tracks every buffer that Rust lends to it and calls back when it
/// is collected. Below this size a copy costs less than that.
const COPY_LIMIT: usize = 8 * 1024;

impl Node {
    /// Hand owned bytes to JavaScript as a `Uint8Array`.
    pub(super) fn give_bytes(self, bytes: Vec<u8>) -> JsResult<Self> {
        use napi::bindgen_prelude::{ToNapiValue, Uint8Array};

        if bytes.is_empty() || bytes.len() > COPY_LIMIT {
            return self.root(Uint8Array::from(bytes).into_unknown(&self.env())?);
        }
        let mut data = ptr::null_mut();
        let buffer =
            self.raw_output(|result| unsafe { sys::napi_create_arraybuffer(self.0, bytes.len(), &mut data, result) })?;
        if data.is_null() {
            return Err(self.error("TypeError", "Invalid SDK byte array copy"));
        }
        // The new buffer has exactly this length and is not visible to JavaScript yet.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), data.cast::<u8>(), bytes.len()) };
        self.output(|result| unsafe {
            sys::napi_create_typedarray(self.0, sys::TypedarrayType::uint8_array, bytes.len(), buffer, 0, result)
        })
    }

    // Copy inside the engine for both shared and ordinary views. Rust borrows
    // only the new, non-shared ArrayBuffer allocated by Node-API.
    pub(super) fn with_effect_bytes<T>(self, source: &Value, read: impl FnOnce(&[u8]) -> T) -> JsResult<Self, T> {
        self.with_typed_bytes(source, TypedCopy::Bytes, read)
    }

    fn with_typed_bytes<T>(
        self,
        source: &Value,
        format: TypedCopy,
        read: impl FnOnce(&[u8]) -> T,
    ) -> JsResult<Self, T> {
        let source_value = self.raw(source)?;
        let mut kind = 0;
        let mut length = 0;
        self.check(unsafe {
            sys::napi_get_typedarray_info(
                self.0,
                source_value,
                &mut kind,
                &mut length,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        })?;
        let (expected_kind, width) = format.layout();
        if kind != expected_kind {
            return Err(self.error("TypeError", "Unexpected SDK typed array kind"));
        }
        if length == 0 {
            return Ok(read(&[]));
        }
        let size = length
            .checked_mul(width)
            .and_then(|size| isize::try_from(size).ok().map(|_| size))
            .ok_or_else(|| self.error("RangeError", "SDK typed array is too large"))?;
        let buffer =
            self.raw_output(|result| unsafe { sys::napi_create_arraybuffer(self.0, size, ptr::null_mut(), result) })?;
        let view = self.output(|result| unsafe {
            sys::napi_create_typedarray(self.0, expected_kind, length, buffer, 0, result)
        })?;
        self.call_static(&view, "set", std::slice::from_ref(source))?;
        let mut data = ptr::null_mut();
        let mut copied_length = 0;
        self.check(unsafe { sys::napi_get_arraybuffer_info(self.0, buffer, &mut data, &mut copied_length) })?;
        if copied_length != size || data.is_null() {
            return Err(self.error("TypeError", "Invalid SDK byte array copy"));
        }
        // Callers consume the local slice without invoking JavaScript.
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) };
        Ok(read(bytes))
    }
}
