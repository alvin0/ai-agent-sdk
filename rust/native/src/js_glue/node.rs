//! Node-API environment helpers for the Js binding.

use super::{JsError, Node, Value};
use ai_agent_sdk_core::js_glue::JsResult;
use napi::{
    Env,
    bindgen_prelude::{Error, Unknown},
    sys,
};
use std::ptr;

impl Node {
    pub(super) fn env(self) -> Env {
        Env::from_raw(self.0)
    }

    // V8 ToObject can throw on a nullish property receiver while Node-API
    // returns napi_object_expected. Drain the original exception even then,
    // so callers that catch the error can safely continue in this callback.
    pub(super) fn exception_pending(self) -> bool {
        let mut pending = false;
        unsafe { sys::napi_is_exception_pending(self.0, &mut pending) == sys::Status::napi_ok && pending }
    }

    pub(super) fn check(self, status: sys::napi_status) -> JsResult<Self, ()> {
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

    pub(super) fn returned(self, value: &Value) -> JsResult<Self, Unknown<'static>> {
        Ok(unsafe { Unknown::from_raw_unchecked(self.0, self.raw(value)?) })
    }
}
