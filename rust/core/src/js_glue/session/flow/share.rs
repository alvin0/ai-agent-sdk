use super::{Flow, Js, JsResult};
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    /// Admit the program grants of a run, or return the absent option.
    pub(super) fn program_config(&self, [grants, tools, choice, restricted]: [J::Value; 4]) -> JsResult<J> {
        let js = self.js;
        if !js.truthy(&grants) {
            return Ok(grants);
        }
        let entry = js.record_static(&[
            ("experimentalPrograms", grants),
            ("nativeTools", tools),
            ("toolChoice", choice),
            ("restricted", restricted),
        ])?;
        let admitted = self.h("admitEntry", &[entry, js.string("Programs")])?;
        js.get_static(&js.get_static(&admitted, "plan")?, "programs")
    }
}

impl<J: Js> Flow<J> {
    /// Replaced instance methods can call the original. Give that method a
    /// detached backing store before the next transition borrows the session.
    pub(super) fn stores(&self, owner: &J::Value, history: J::Value, memory: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.state(owner)?;
        let engine = js.get_static(&state, "engine")?;
        let bound = js.get_static(&engine, "callerStores")?;
        if js.truthy(&history)
            && self.flag(&state, "linkedHistory")?
            && js.is_undefined(&js.opt_get_static(&bound, "0")?)
        {
            let options = js.get_static(owner, "options")?;
            let restored = js.call_static(
                &js.get_static(&self.host, "History")?,
                "fromSnapshot",
                &[
                    js.call_static(&history, "snapshot", &[])?,
                    js.get_static(&options, "historyLimits")?,
                    js.call_static(&history, "imageRetentionPolicy", &[])?,
                ],
            )?;
            js.set_static(&history, "host", &js.get_static(&restored, "host")?)?;
        }
        if js.truthy(&memory) && self.flag(&state, "linkedMemory")? && js.is_undefined(&js.opt_get_static(&bound, "1")?)
        {
            let limits = js.get_static(&js.get_static(owner, "definition")?, "memory")?;
            let restored = js.call_static(
                &js.get_static(&self.host, "AgentMemory")?,
                "fromSnapshot",
                &[js.call_static(&memory, "snapshot", &[])?, limits],
            )?;
            let records = js.get_static(&restored, "records")?;
            js.call_static(&records, "rebind", from_ref(&memory))?;
            js.set_static(&memory, "records", &records)?;
            js.set_static(&state, "sharedMemory", &js.boolean(true))?;
        }
        crate::js_glue::caller_store::extend(js, &engine, history, memory)?;
        Ok(js.undefined())
    }
}
