use ai_agent_sdk_core::history::journal::Journal;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct HistoryJournal {
    inner: Journal,
}

#[wasm_bindgen]
impl HistoryJournal {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = commit)]
    pub fn commit(&mut self, replacements: &[u8], stored_bytes: f64) {
        self.inner.commit(replacements, stored_bytes);
    }

    #[wasm_bindgen(js_name = length)]
    pub fn length(&self) -> u32 {
        self.inner.len()
    }

    #[wasm_bindgen(js_name = payloadSlots)]
    pub fn payload_slots(&self) -> Vec<u32> {
        self.inner.payload_slots().to_vec()
    }

    #[wasm_bindgen(js_name = generation)]
    pub fn generation(&self) -> u32 {
        self.inner.generation()
    }

    #[wasm_bindgen(js_name = storedBytes)]
    pub fn stored_bytes(&self) -> f64 {
        self.inner.stored_bytes()
    }

    #[wasm_bindgen(js_name = subtractBytes)]
    pub fn subtract_bytes(&mut self, delta: f64) {
        self.inner.subtract_bytes(delta);
    }

    #[wasm_bindgen(js_name = resetImages)]
    pub fn reset_images(&mut self) {
        self.inner.reset_images();
    }

    #[wasm_bindgen(js_name = addImages)]
    pub fn add_images(&mut self, first: u32, counts: &[u32], persist: bool) {
        self.inner.add_images(first, counts, persist);
    }

    #[wasm_bindgen(js_name = storedImagePlan)]
    pub fn stored_image_plan(&self, count: u32) -> Vec<u32> {
        self.inner.stored_image_plan(count)
    }

    #[wasm_bindgen(js_name = removeImages)]
    pub fn remove_images(&mut self, count: u32) {
        self.inner.remove_images(count);
    }

    #[wasm_bindgen(js_name = retainMetrics)]
    pub fn retain_metrics(&mut self, persisted: bool, count: f64, bytes: f64) {
        self.inner.retain_metrics(persisted, count, bytes);
    }

    #[wasm_bindgen(js_name = imageMetrics)]
    pub fn image_metrics(&self) -> Vec<f64> {
        self.inner.image_metrics().to_vec()
    }
}
