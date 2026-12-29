use super::{Flow, Js, JsResult, Operation};

impl<J: Js> Flow<J> {
    pub(super) fn foreign(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let history = js.get_static(owner, "currentHistory")?;
        Ok(js.boolean(!js.is_instance(&history, &js.get_static(&self.host, "History")?)?))
    }
    pub(super) fn session_error(&self, owner: &J::Value) -> JsResult<J> {
        let js = self.js;
        let denial = js.record_static(&[("closed", self.map("closed", "has", std::slice::from_ref(owner))?)])?;
        self.h(
            "hostError",
            &[self.h("sessionBinding", &[js.record_static(&[("denial", denial)])?])?],
        )
    }
    pub(super) fn enter(
        &self,
        owner: &J::Value,
        invocation: J::Value,
        operation: Operation<'_, J::Value>,
    ) -> JsResult<J> {
        self.h(
            "enterSession",
            &[
                owner.clone(),
                invocation,
                self.js.string(operation.op),
                operation.config.clone(),
                operation.instructions.clone(),
            ],
        )
    }
}
