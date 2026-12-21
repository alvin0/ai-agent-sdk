use super::{Env, Result, RustTask, Unknown, napi};

#[napi]
impl RustTask {
    #[napi(js_name = "iterateOwned")]
    pub fn iterate_owned(&self, env: Env, args: Unknown<'_>) -> Result<Unknown<'static>> {
        crate::js_glue::iterate_owned_task(env, args, self.take_bridge()?)
    }
}
