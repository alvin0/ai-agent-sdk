//! What the registry says about the models of a compaction. Pressure checks share a session budget.
use super::{Js, JsResult, Run, Scope};

impl<J: Js> Run<J> {
    /// The context window of the model of the agent and what its answers take of it.
    /// Without an answer of the registry there is no budget.
    pub(super) async fn budget(&self, s: &Scope<J>, config: &J::Value) -> JsResult<J> {
        let j = self.h.j;
        let [provider, model, max] = j.read_slots(config, ["provider", "model", "maxTokens"])?;
        let key = self.model_key(&[provider.clone(), model.clone(), max])?;
        let known = j.get_static(&self.h.memo, "budget")?;
        if !j.is_undefined(&known) && j.equal(&j.get_static(&known, "key")?, &key) {
            return j.get_static(&known, "value");
        }
        let value = match self.model_info(s, [&provider, &model], false).await {
            Ok(info) => self.h.call("modelCompactionBudget", &[config.clone(), info])?,
            Err(_) if j.is_undefined(&j.get_static(&self.policy, "maxInputTokens")?) => {
                if self.is(&self.delivery, "trigger", "pressure")? {
                    return Ok(j.undefined());
                }
                return Ok(j.null());
            }
            Err(_) => j.null(),
        };
        self.remember("budget", &key, &value)?;
        Ok(value)
    }

    /// The longest answer and the context window of the model that writes the summary. The error
    /// of the registry only counts when there is something to summarize.
    pub(super) async fn summary_model(
        &self,
        s: &Scope<J>,
        [provider, model]: [&J::Value; 2],
    ) -> JsResult<J, ([J::Value; 2], Option<J::Error>)> {
        let j = self.h.j;
        // A manual summary performs its own lookup before prepareCall, even
        // when the pressure check already knows the active model.
        let manual = self.is(&self.delivery, "trigger", "manual")?;
        let info = match self.model_info(s, [provider, model], manual).await {
            Ok(info) => info,
            Err(error) => return Ok(([j.undefined(), j.undefined()], Some(error))),
        };
        let context = j.get_static(&info, "context")?;
        let window = j.opt_get_static(&context, "contextWindow")?;
        Ok(([j.get_static(&info, "maxOutputTokens")?, window], None))
    }

    async fn model_info(&self, s: &Scope<J>, [provider, model]: [&J::Value; 2], refresh: bool) -> JsResult<J> {
        let j = self.h.j;
        let key = self.model_key(&[provider.clone(), model.clone()])?;
        let known = j.get_static(&self.h.memo, "info")?;
        if !refresh && !j.is_undefined(&known) && j.equal(&j.get_static(&known, "key")?, &key) {
            return j.get_static(&known, "value");
        }
        let args = [provider.clone(), model.clone(), self.signal.clone()];
        let info = s
            .wait_result(j.call_static(&self.registry, "resolveModelInfo", &args))
            .await?;
        self.remember("info", &key, &info)?;
        Ok(info)
    }

    fn model_key(&self, parts: &[J::Value]) -> JsResult<J> {
        let j = self.h.j;
        j.call_static(&j.array(parts)?, "join", &[j.string("\0")])
    }

    fn remember(&self, name: &'static str, key: &J::Value, value: &J::Value) -> JsResult<J, ()> {
        let j = self.h.j;
        let entry = j.record_static(&[("key", key.clone()), ("value", value.clone())])?;
        j.set_static(&self.h.memo, name, &entry)
    }
}
