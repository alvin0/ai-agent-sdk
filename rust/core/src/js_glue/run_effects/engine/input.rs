use super::{Js, JsResult, Run};

impl<J: Js> Run<J> {
    // Skills follow the initial spawn controls. Disclosure only extends that prefix.
    pub(super) fn lead_schemas(&self, fixed: J::Value, tools: J::Value, layout: &J::Value) -> JsResult<J> {
        let j = self.js;
        let [after, skills, eager, provider] = j.read_slots(layout, ["after", "skills", "eager", "provider"])?;
        let fixed = j.elements(&fixed)?;
        let tools = j.elements(&tools)?;
        let count = |v| {
            j.numeric(v)
                .and_then(|n| n.to_string().parse::<usize>().ok())
                .unwrap_or_default()
        };
        let layout = crate::run_engine::stage_request::LeadLayout {
            after: count(&after),
            skills: count(&skills),
            eager: j.truthy(&eager),
        };
        let mut fixed = layout.merge(fixed, tools, |tool| {
            j.get_static(tool, "name").map(|name| j.text(&name))
        })?;
        crate::team::worker_launch::append_provider(&mut fixed, j.text(&provider).as_deref(), |tool, name| {
            j.get_static(tool, "name")
                .map(|key| j.text(&key).as_deref() == Some(name))
        })?;
        j.array(&fixed)
    }
}
