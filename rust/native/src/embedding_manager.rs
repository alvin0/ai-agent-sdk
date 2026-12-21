use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::embedding::activation::Activation;
use ai_agent_sdk_core::embedding::manager::{HandleCache, Topology};
use napi::{
    Env, JsValue,
    bindgen_prelude::{Result, Uint32ArraySlice},
};
use napi_derive::napi;

#[napi]
pub struct EmbeddingHandleCache {
    inner: HandleCache,
}

#[napi]
impl EmbeddingHandleCache {
    #[napi(constructor)]
    pub fn new(capacity: u32) -> Self {
        Self {
            inner: HandleCache::new(capacity),
        }
    }

    #[napi]
    pub fn touch(&mut self, id: u32) -> u32 {
        self.inner.touch(id)
    }

    #[napi]
    pub fn clear(&mut self) {
        self.inner.clear();
    }
}

#[napi]
pub struct EmbeddingTopology {
    inner: Topology,
}

#[napi]
impl EmbeddingTopology {
    #[napi(constructor)]
    pub fn new(env: Env, words: Uint32ArraySlice<'_>) -> Result<Self> {
        let words = prepare_typed_array(&env, &words)?;
        Ok(Self {
            inner: Topology::new(&words),
        })
    }

    #[napi]
    pub fn resolve(&self, route: u32, model: u32) -> u32 {
        self.inner.resolve(route, model)
    }

    #[napi]
    pub fn conflict(&self, route: u32, owner: u32, models: Uint32ArraySlice<'_>) -> Result<u32> {
        let models = prepare_typed_array(&Env::from_raw(models.value().env), &models)?;
        Ok(self.inner.conflict(route, owner, &models))
    }
}

#[napi]
#[derive(Default)]
pub struct EmbeddingActivation {
    inner: Activation,
}

#[napi]
impl EmbeddingActivation {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn can_setup(&self) -> bool {
        self.inner.can_setup()
    }

    #[napi]
    pub fn can_dispose(&self) -> bool {
        self.inner.can_dispose()
    }

    #[napi]
    pub fn seal(&mut self) {
        self.inner.seal();
    }

    #[napi]
    pub fn commit(&mut self) {
        self.inner.commit();
    }

    #[napi]
    pub fn begin_cleanup(&mut self) -> u8 {
        self.inner.begin_cleanup()
    }
}

#[napi]
pub struct EmbeddingCompositionState(ai_agent_sdk_core::composition::EmbeddingState);

#[napi]
impl EmbeddingCompositionState {
    #[napi(constructor)]
    pub fn new(capacity: u32) -> Self {
        Self(ai_agent_sdk_core::composition::EmbeddingState::new(capacity))
    }

    #[napi]
    pub fn apply(&mut self, operation: String, input: String) -> Result<String> {
        self.0
            .binding(&operation, &input)
            .map_err(|error| napi::Error::from_reason(error.to_string()))
    }
}
