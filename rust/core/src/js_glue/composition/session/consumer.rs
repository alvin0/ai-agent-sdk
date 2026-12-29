use super::{Js, JsResult, Session};
use crate::js_glue::promise::Scope;
pub(super) use crate::run_engine::host_plan::read::Observation;

pub(super) struct Consumer<'a, J: Js> {
    pub(super) session: &'a Session<J>,
    pub(super) handle: &'a J::Value,
    pub(super) options: &'a J::Value,
    pub(super) mode: Observation,
}

impl<J: Js> Consumer<'_, J> {
    pub(super) async fn pending(&self, scope: &Scope<J>, result: J::Value) -> JsResult<J> {
        let js = self.session.js;
        if let Err(error) = self.consume(scope).await {
            js.call(self.handle, "abort", &[])?;
            let _ = scope.wait_result(Ok(result)).await;
            return Err(error);
        }
        scope.wait_result(Ok(result)).await
    }

    fn listen(&self, name: &str) -> JsResult<J> {
        let js = self.session.js;
        let plan = match self.mode.bounded() {
            Some(report) => js.record_static(&[
                ("resources", js.get_static(&self.session.host, "resources")?),
                ("timeout", js.number(self.session.observer_timeout)),
                ("report", js.boolean(report)),
                ("code", js.string(Observation::FAILURE)),
                ("message", js.string(Observation::MESSAGE)),
            ])?,
            None => js.undefined(),
        };
        let args = [self.handle.clone(), self.options.clone(), plan];
        self.session.hook(name, &args)
    }

    pub(super) fn run(&self) -> JsResult<J> {
        self.listen("consumeRuntimeRun")
    }

    pub(super) async fn consume(&self, scope: &Scope<J>) -> JsResult<J, ()> {
        scope.wait_result(self.listen("consumeRunEvents")).await?;
        Ok(())
    }
}
