use ai_agent_sdk_core::tool::waits::ProgramWaits;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct ProgramWaitState {
    inner: ProgramWaits,
}

#[napi]
impl ProgramWaitState {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn start(&mut self) -> f64 {
        self.inner.start()
    }

    #[napi]
    pub fn release(&mut self, id: u32) -> bool {
        self.inner.release(id)
    }

    #[napi]
    pub fn subscribe(&mut self, id: u32) -> f64 {
        self.inner.subscribe(id)
    }

    #[napi]
    pub fn unsubscribe(&mut self, id: u32) {
        self.inner.unsubscribe(id);
    }

    #[napi]
    pub fn next_subscriber(&self, id: u32) -> u32 {
        self.inner.next_subscriber(id)
    }

    #[napi]
    pub fn timer(&mut self, remaining: f64, now: f64) -> u32 {
        self.inner.timer(remaining, now)
    }

    #[napi]
    pub fn timer_event(&mut self, id: u32, waiting: bool, now: f64) -> f64 {
        self.inner.timer_event(id, waiting, now)
    }

    #[napi]
    pub fn drop_timer(&mut self, id: u32) {
        self.inner.drop_timer(id);
    }
}
