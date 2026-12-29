use crate::typed_array::unpack_f64_words;
use ai_agent_sdk_core::js_glue::embedding_packet::Flow;
use napi::bindgen_prelude::{Error, Result, Utf16String};
use napi_derive::napi;

/// One typed embedding call.
#[derive(Default)]
#[napi]
pub struct EmbeddingFlow {
    inner: Flow,
}

#[napi]
impl EmbeddingFlow {
    /// Create an unstarted call.
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Native transport uses an owned copy of UTF-16 words, including unpaired units.
    #[napi]
    pub fn packed(&self) -> bool {
        true
    }

    /// Process a standalone retry receipt.
    #[napi]
    pub fn recover(&self, packet: String) -> String {
        self.inner.recover(&packet)
    }

    /// Forward the start receipt.
    #[napi]
    pub fn start(&mut self, packet: String, bytes: Utf16String) -> Result<String> {
        let (pairs, rest) = bytes.as_chunks::<2>();
        if !rest.is_empty() {
            return Err(invalid());
        }
        let bytes: Vec<_> = pairs
            .iter()
            .map(|[x, y]| {
                let [a, b] = x.to_ne_bytes();
                let [c, d] = y.to_ne_bytes();
                u32::from_ne_bytes([a, b, c, d])
            })
            .collect();
        Ok(self.inner.start(&packet, &bytes))
    }

    /// Forward the poll receipt.
    #[napi]
    pub fn poll(&mut self, cancelled: bool) -> String {
        self.inner.poll(cancelled)
    }

    /// Forward the lengths receipt.
    #[napi]
    pub fn lengths(&mut self, words: Utf16String) -> Result<String> {
        let words = unpack_f64_words(&words).ok_or_else(invalid)?.collect::<Vec<_>>();
        Ok(self.inner.lengths(&words))
    }

    /// Forward the measured receipt.
    #[napi]
    pub fn measured(&mut self, words: Utf16String) -> Result<String> {
        let words = unpack_f64_words(&words).ok_or_else(invalid)?.collect::<Vec<_>>();
        Ok(self.inner.measured(&words))
    }

    /// Forward the read receipt.
    #[napi]
    pub fn read(&mut self, packet: String, words: Utf16String) -> Result<String> {
        let words = unpack_f64_words(&words).ok_or_else(invalid)?.collect::<Vec<_>>();
        Ok(self.inner.read(&packet, &words))
    }

    /// Forward the sent receipt.
    #[napi]
    pub fn sent(&mut self, id: u32, words: Utf16String) -> Result<String> {
        let words = unpack_f64_words(&words).ok_or_else(invalid)?.collect::<Vec<_>>();
        Ok(self.inner.sent(id, &words))
    }

    /// Forward the failed receipt.
    #[napi]
    pub fn failed(&mut self, id: u32, code: String, words: Utf16String) -> Result<String> {
        let words = unpack_f64_words(&words).ok_or_else(invalid)?.collect::<Vec<_>>();
        Ok(self.inner.failed(id, &code, &words))
    }

    /// Forward the fault receipt.
    #[napi]
    pub fn fault(&mut self, id: Option<u32>) -> String {
        self.inner.fault(id)
    }

    /// Forward the drawn receipt.
    #[napi]
    pub fn drawn(&mut self, id: u32, value: f64) -> String {
        self.inner.drawn(id, value)
    }

    /// Forward the waited receipt.
    #[napi]
    pub fn waited(&mut self, id: u32, value: f64, cancelled: bool) -> String {
        self.inner.waited(id, value, cancelled)
    }

    /// Forward the written receipt.
    #[napi]
    pub fn written(&mut self, id: u32) -> String {
        self.inner.written(id)
    }

    /// Cancel an unstarted request.
    #[napi]
    pub fn skip(&mut self, id: u32) -> String {
        self.inner.skip(id)
    }

    /// Forward the check receipt.
    #[napi]
    pub fn check(&self, words: Utf16String) -> Result<String> {
        let words = unpack_f64_words(&words).ok_or_else(invalid)?.collect::<Vec<_>>();
        Ok(self.inner.check(&words))
    }

    /// Forward the usage receipt.
    #[napi]
    pub fn usage(&mut self, words: Utf16String) -> Result<String> {
        let words = unpack_f64_words(&words).ok_or_else(invalid)?.collect::<Vec<_>>();
        Ok(self.inner.usage(&words))
    }
}

fn invalid() -> Error {
    Error::from_reason("invalid embedding words")
}
