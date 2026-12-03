use ai_agent_sdk_core::interop;
use napi_derive::napi;

#[napi]
pub struct TeamSynthesisGuard {
    inner: interop::TeamSynthesisGuard,
}

#[napi]
impl TeamSynthesisGuard {
    #[napi(constructor)]
    pub fn new(revision: f64, limit: f64) -> Self {
        Self {
            inner: interop::TeamSynthesisGuard::new(revision, limit),
        }
    }

    #[napi]
    pub fn observe(&mut self, revision: f64, outstanding: f64) {
        self.inner.observe(revision, outstanding);
    }

    #[napi]
    pub fn wake(&mut self) {
        self.inner.wake();
    }

    #[napi(getter)]
    pub fn used(&self) -> f64 {
        self.inner.used()
    }

    #[napi(getter)]
    pub fn exhausted(&self) -> bool {
        self.inner.exhausted()
    }
}
