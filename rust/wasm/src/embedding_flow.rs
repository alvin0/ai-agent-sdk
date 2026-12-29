use ai_agent_sdk_core::js_glue::embedding_packet::Flow;
use wasm_bindgen::prelude::wasm_bindgen;

/// One typed embedding call.
#[derive(Default)]
#[wasm_bindgen]
pub struct EmbeddingFlow {
    inner: Flow,
}

#[wasm_bindgen]
impl EmbeddingFlow {
    /// Create an unstarted call.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Process a standalone retry receipt.
    #[wasm_bindgen]
    pub fn recover(&self, packet: &str) -> String {
        self.inner.recover(packet)
    }

    /// Forward the start receipt.
    #[wasm_bindgen]
    pub fn start(&mut self, packet: &str, bytes: &[u32]) -> String {
        self.inner.start(packet, bytes)
    }

    /// Forward the poll receipt.
    #[wasm_bindgen]
    pub fn poll(&mut self, cancelled: bool) -> String {
        self.inner.poll(cancelled)
    }

    /// Forward the lengths receipt.
    #[wasm_bindgen]
    pub fn lengths(&mut self, words: &[f64]) -> String {
        self.inner.lengths(words)
    }

    /// Forward the measured receipt.
    #[wasm_bindgen]
    pub fn measured(&mut self, words: &[f64]) -> String {
        self.inner.measured(words)
    }

    /// Forward the read receipt.
    #[wasm_bindgen]
    pub fn read(&mut self, packet: &str, words: &[f64]) -> String {
        self.inner.read(packet, words)
    }

    /// Forward the sent receipt.
    #[wasm_bindgen]
    pub fn sent(&mut self, id: u32, words: &[f64]) -> String {
        self.inner.sent(id, words)
    }

    /// Forward the failed receipt.
    #[wasm_bindgen]
    pub fn failed(&mut self, id: u32, code: &str, words: &[f64]) -> String {
        self.inner.failed(id, code, words)
    }

    /// Forward the fault receipt.
    #[wasm_bindgen]
    pub fn fault(&mut self, id: Option<u32>) -> String {
        self.inner.fault(id)
    }

    /// Forward the drawn receipt.
    #[wasm_bindgen]
    pub fn drawn(&mut self, id: u32, value: f64) -> String {
        self.inner.drawn(id, value)
    }

    /// Forward the waited receipt.
    #[wasm_bindgen]
    pub fn waited(&mut self, id: u32, value: f64, cancelled: bool) -> String {
        self.inner.waited(id, value, cancelled)
    }

    /// Forward the written receipt.
    #[wasm_bindgen]
    pub fn written(&mut self, id: u32) -> String {
        self.inner.written(id)
    }

    /// Cancel an unstarted request.
    #[wasm_bindgen]
    pub fn skip(&mut self, id: u32) -> String {
        self.inner.skip(id)
    }

    /// Forward the check receipt.
    #[wasm_bindgen]
    pub fn check(&self, words: &[f64]) -> String {
        self.inner.check(words)
    }

    /// Forward the usage receipt.
    #[wasm_bindgen]
    pub fn usage(&mut self, words: &[f64]) -> String {
        self.inner.usage(words)
    }
}
