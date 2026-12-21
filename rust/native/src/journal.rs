use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::history::journal::Journal;
use napi::bindgen_prelude::{Float64Array, Result, Uint8ArraySlice, Uint32Array, Uint32ArraySlice};
use napi::{Env, JsValue};
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct HistoryJournal {
    inner: Journal,
}

#[napi]
impl HistoryJournal {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi(js_name = "commit")]
    pub fn commit(&mut self, env: Env, replacements: Uint8ArraySlice<'_>, stored_bytes: f64) -> Result<()> {
        let replacements = prepare_typed_array(&env, &replacements)?;
        self.inner.commit(&replacements, stored_bytes);
        Ok(())
    }

    #[napi(js_name = "length")]
    pub fn length(&self) -> u32 {
        self.inner.len()
    }

    #[napi(js_name = "payloadSlots")]
    pub fn payload_slots(&self) -> Uint32Array {
        self.inner.payload_slots().to_vec().into()
    }

    #[napi(js_name = "generation")]
    pub fn generation(&self) -> u32 {
        self.inner.generation()
    }

    #[napi(js_name = "storedBytes")]
    pub fn stored_bytes(&self) -> f64 {
        self.inner.stored_bytes()
    }

    #[napi(js_name = "subtractBytes")]
    pub fn subtract_bytes(&mut self, delta: f64) {
        self.inner.subtract_bytes(delta);
    }

    #[napi(js_name = "resetImages")]
    pub fn reset_images(&mut self) {
        self.inner.reset_images();
    }

    #[napi(js_name = "addImages")]
    pub fn add_images(&mut self, first: u32, counts: Uint32ArraySlice<'_>, persist: bool) -> Result<()> {
        let counts = prepare_typed_array(&Env::from_raw(counts.value().env), &counts)?;
        self.inner.add_images(first, &counts, persist);
        Ok(())
    }

    #[napi(js_name = "storedImagePlan")]
    pub fn stored_image_plan(&self, count: u32) -> Uint32Array {
        self.inner.stored_image_plan(count).into()
    }

    #[napi(js_name = "removeImages")]
    pub fn remove_images(&mut self, count: u32) {
        self.inner.remove_images(count);
    }

    #[napi(js_name = "retainMetrics")]
    pub fn retain_metrics(&mut self, persisted: bool, count: f64, bytes: f64) {
        self.inner.retain_metrics(persisted, count, bytes);
    }

    #[napi(js_name = "imageMetrics")]
    pub fn image_metrics(&self) -> Float64Array {
        self.inner.image_metrics().to_vec().into()
    }
}
