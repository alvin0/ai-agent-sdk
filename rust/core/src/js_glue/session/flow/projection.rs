use super::drive::Prepared;
use super::{Flow, Js, JsResult};

/// The tools or schemas of one section: rows that Rust holds, or a list of the host.
enum Group<V> {
    Rows(Vec<V>),
    Host(V),
}
type Groups<'a, V> = &'a [(&'static str, Group<V>)];

impl<J: Js> Flow<J> {
    pub(super) fn effects(&self, frame: &Prepared<J::Value>, slots: &J::Value, model: J::Value) -> JsResult<J> {
        let js = self.js;
        let request = &frame.model.request;
        let owners = js.get_static(&self.host, "messageOwners")?;
        let engine = js.get_static(&frame.setup.state, "engine")?;
        js.call_static(&owners, "set", &[request.clone(), engine.clone()])?;
        let effects = self.h(
            "runEffects",
            &[
                js.get_static(&frame.setup.inputs, "registry")?,
                request.clone(),
                frame.setup.tools.clone(),
                model,
                js.undefined(),
                slots.clone(),
                frame.ids.first.clone(),
            ],
        )?;
        crate::js_glue::caller_store::errors(js, &engine, &effects)?;
        Ok(effects)
    }
    // Snapshot each group separately. A getter in an earlier group can
    // replace handles in a later group, but not in its own snapshot.
    fn ordered(&self, layout: &J::Value, key: &'static str, groups: Groups<'_, J::Value>) -> JsResult<J> {
        let js = self.js;
        let project = |item: J::Value| {
            if key == "question" {
                js.get_static(&item, "name")
            } else {
                Ok(item)
            }
        };
        let mut out = Vec::new();
        for section in js.elements(&js.get_static(layout, key)?)? {
            let name = js.text(&section).unwrap_or_default();
            let rows = match groups.iter().find(|(key, _)| *key == name) {
                Some((_, Group::Rows(rows))) => rows.clone(),
                Some((_, Group::Host(list))) => js.elements(&self.h("handles", std::slice::from_ref(list))?)?,
                None => return Err(js.error("Error", "Unknown tool section")),
            };
            for item in rows {
                out.push(project(item)?);
            }
        }
        js.array(&out)
    }
    pub(super) fn project_surface(
        &self,
        layout: J::Value,
        interactive: J::Value,
        (tools, native): (&J::Value, J::Value),
    ) -> JsResult<J, [J::Value; 3]> {
        let js = self.js;
        let mut schemas = Vec::new();
        let mut ends = Vec::new();
        for section in js.elements(&js.get_static(&layout, "schemas")?)? {
            match js.text(&section).as_deref() {
                Some("callable") => {
                    let batch = self.h(
                        "projectCallable",
                        &[tools.clone(), js.get_static(&self.host, "toolSchema")?],
                    )?;
                    schemas.extend(js.elements(&batch)?);
                }
                Some("clarification") => {
                    schemas.push(self.h("clarificationSchema", std::slice::from_ref(&interactive))?)
                }
                Some("selfCheck") => schemas.push(self.h("selfCheckSchema", &[])?),
                _ => {}
            }
            ends.push((section, schemas.len()));
        }
        let boundary = js.get_static(&layout, "runtimeAfter")?;
        let count = ends
            .into_iter()
            .rev()
            .find(|(section, _)| js.equal(section, &boundary))
            .map_or_else(|| js.undefined(), |(_, n)| js.number(n as f64));
        let list = js.array(&schemas)?;
        let groups = [("schemas", Group::Rows(schemas)), ("native", Group::Host(native))];
        let model = self.ordered(&layout, "model", &groups)?;
        Ok([list, count, model])
    }
    pub(super) fn project_program(
        &self,
        d: &J::Value,
        catalog: J::Value,
        (tools, question): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let chosen = self.project(&tools)?;
        let schemas = js.get_static(d, "schemas")?;
        let slice = js.get_static(&schemas, "slice")?;
        let controls = js.invoke(&slice, &schemas, &[js.get_static(&catalog, "trailing")?])?;
        let native = js.get_static(&js.get_static(d, "definition")?, "nativeTools")?;
        let layout = js.get_static(&js.get_static(d, "profile")?, "surface")?;
        let groups = [
            ("chosen", Group::Host(chosen.clone())),
            ("controls", Group::Host(controls)),
            ("native", Group::Host(native)),
            ("question", Group::Host(question)),
        ];
        let all = self.ordered(&layout, "program", &groups)?;
        let result = js.record_static(&[
            ("tools", self.h("handles", &[tools])?),
            ("schemas", chosen),
            ("allSchemas", all.clone()),
            ("mode", js.get_static(&catalog, "mode")?),
        ])?;
        let names = self.ordered(&layout, "question", &groups)?;
        let object = js.global_value("Object")?;
        let assign = js.get_static(&object, "assign")?;
        let widths = self.h(
            "programRequestWidths",
            &[
                js.get_static(&js.get_static(d, "inputs")?, "maxModelRequestBytes")?,
                js.get_static(d, "request")?,
                all,
                names,
                js.get_static(d, "forced")?,
            ],
        )?;
        js.invoke(&assign, &object, &[result, widths])
    }
}
