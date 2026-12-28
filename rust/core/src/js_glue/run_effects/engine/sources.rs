//! Prepare the tools of the sources of a run.
use super::super::hooks;
use super::{Js, JsResult, Run};
use crate::js_glue::promise::promise;

impl<J: Js> Run<J> {
    pub(super) fn before_prompt(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        let discover = self.direct("discoverSkills")?;
        if j.is_undefined(&discover) || !j.is_undefined(&self.get("listed")?) {
            return Ok(j.undefined());
        }
        let payload = j.get_static(&j.get_static(effect, "request")?, "payload")?;
        if !j.equal(&j.get_static(&payload, "kind")?, &j.string("userPromptSubmit")) {
            return Ok(j.undefined());
        }
        let listed = j.record_static(&[("discover", discover)])?;
        self.put("listed", &listed)?;
        Ok(listed)
    }

    /// The run looks for its skills before it takes the tools of its sources.
    pub(super) fn prepare_sources(&self, effect: &J::Value) -> JsResult<J> {
        let j = self.js;
        let id = j.get_static(effect, "id")?;
        let direct = self.parent("direct")?;
        let bind = self.bind(|s, [tools, ..]| {
            s.put("tools", &tools)?;
            Ok(s.js.undefined())
        })?;
        let inputs = [
            j.opt_get_static(&self.get("logContext")?, "logger")?,
            self.get("initialTools")?,
            bind,
            self.field("host", "toolRegistrations")?,
            id.clone(),
        ];
        let accept = move |skills: J::Value| {
            let [logger, tools, bind, registrations, id] = inputs;
            let none = j.undefined();
            hooks::sources(
                j,
                &j.array(&[none, direct.clone(), skills, logger, tools, bind, registrations, id])?,
            )
        };
        let failed = {
            let run = Self::new(j, self.state.clone());
            move |error: J::Error| {
                let failure = run.failed([id, j.caught(error)?, j.undefined(), j.undefined()])?;
                j.set_static(&failure, "skills", &j.boolean(true))?;
                Ok(failure)
            }
        };
        let listed = self.get("listed")?;
        if !j.is_undefined(&listed) {
            return accept(j.get_static(&listed, "value")?);
        }
        let skills = match j.opt_call(&self.parent("direct")?, "discoverSkills", &[]) {
            Ok(skills) if j.is_undefined(&skills) => return accept(skills),
            skills => skills,
        };
        promise(j, move |scope| async move {
            match scope.wait_result(skills).await {
                Ok(skills) => accept(skills),
                Err(error) => failed(error),
            }
        })
    }
}
