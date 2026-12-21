use ai_agent_sdk_core::tool::waits::ProgramWaits;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct ProgramWaitState {
    inner: ProgramWaits,
}

#[wasm_bindgen]
impl ProgramWaitState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start(&mut self) -> f64 {
        self.inner.start()
    }

    pub fn release(&mut self, id: u32) -> bool {
        self.inner.release(id)
    }

    pub fn subscribe(&mut self, id: u32) -> f64 {
        self.inner.subscribe(id)
    }

    pub fn unsubscribe(&mut self, id: u32) {
        self.inner.unsubscribe(id);
    }

    #[wasm_bindgen(js_name = nextSubscriber)]
    pub fn next_subscriber(&self, id: u32) -> u32 {
        self.inner.next_subscriber(id)
    }

    pub fn timer(&mut self, remaining: f64, now: f64) -> u32 {
        self.inner.timer(remaining, now)
    }

    #[wasm_bindgen(js_name = timerEvent)]
    pub fn timer_event(&mut self, id: u32, waiting: bool, now: f64) -> f64 {
        self.inner.timer_event(id, waiting, now)
    }

    #[wasm_bindgen(js_name = dropTimer)]
    pub fn drop_timer(&mut self, id: u32) {
        self.inner.drop_timer(id);
    }
}
