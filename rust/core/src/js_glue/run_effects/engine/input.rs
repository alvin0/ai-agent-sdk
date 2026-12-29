//! Reconstruct incremental history without losing the source-packet identity.
//! Admission measures the same stage projection that the adapter receives.
use super::{Js, JsResult, Run};
use crate::js_glue::callback::member;
use crate::js_glue::{iterable, session::without_tools};

impl<J: Js> Run<J> {
    pub(super) fn model_input(&self) -> JsResult<J> {
        let j = self.js;
        let [base, request, tools, trailing] =
            j.read_slots(&self.state, ["base", "request", "tools", "trailingSchemas"])?;
        let schemas = self.input_schemas(&base, tools, &trailing)?;
        let frozen = self.host("freezePacket", std::slice::from_ref(&request))?;
        let messages = self.host("joinMessages", &[base.clone(), frozen])?;
        let input = self.host("copy", &[base])?;
        if !j.is_undefined(&schemas) {
            j.set_static(&input, "tools", &schemas)?;
        }
        j.set_static(&input, "messages", &messages)?;
        let stage = j.text(&j.get_static(&request, "stage")?);
        self.stage_input(input, stage.as_deref())
    }
    pub(super) fn input_schemas(&self, base: &J::Value, tools: J::Value, trailing: &J::Value) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&tools) {
            return Ok(tools);
        }
        let fixed = j.get_static(base, "tools")?;
        if j.is_undefined(&fixed) {
            return Ok(tools);
        }
        if j.type_of(trailing) == crate::js_glue::Type::Object {
            return self.lead_schemas(fixed, tools, trailing);
        }
        if j.is_undefined(trailing) || j.numeric(trailing) == Some(0.0) {
            return j.call_static(&fixed, "concat", &[tools]);
        }
        let offset = j.number(-j.numeric(trailing).unwrap_or_default());
        let head = j.call_static(&fixed, "slice", &[j.number(0.0), offset.clone()])?;
        let concat = member(j, &head, "concat")?;
        let tail = j.call_static(&fixed, "slice", &[offset])?;
        concat(&[tools, tail])
    }
    // Skills follow the initial spawn controls. Disclosure only extends that prefix.
    fn lead_schemas(&self, fixed: J::Value, tools: J::Value, layout: &J::Value) -> JsResult<J> {
        let j = self.js;
        let [after, skills, eager] = j.read_slots(layout, ["after", "skills", "eager"])?;
        let mut fixed = j.elements(&fixed)?;
        let tools = j.elements(&tools)?;
        let mut split = 0;
        for tool in &tools {
            match j.text(&j.get_static(tool, "name")?).as_deref() {
                Some("spawn_agent" | "spawn_agents") => split += 1,
                Some("close_agent") if j.truthy(&eager) || split == 0 => split += 1,
                _ => break,
            }
        }
        let count = |v| {
            j.numeric(v)
                .and_then(|n| n.to_string().parse::<usize>().ok())
                .unwrap_or_default()
        };
        let tail = fixed.len().saturating_sub(count(&after));
        let start = tail.saturating_sub(count(&skills));
        let mut first = tools.into_iter();
        let leading = first.by_ref().take(split).collect::<Vec<_>>();
        fixed.splice(tail..tail, first);
        fixed.splice(start..start, leading);
        j.array(&fixed)
    }
    fn stage_input(&self, input: J::Value, stage: Option<&str>) -> JsResult<J> {
        let j = self.js;
        use crate::run_engine::ModelStage;
        let stage = match stage {
            Some("process") => ModelStage::Process,
            Some("final") => ModelStage::Final,
            Some("forcedFinal") => ModelStage::ForcedFinal,
            _ => ModelStage::Standard,
        };
        // Preserve the observable late read of the catalog on the final request.
        let tools =
            stage == ModelStage::Final && j.truthy(&j.opt_get_static(&j.get_static(&input, "tools")?, "length")?);
        let change = stage.request_change(tools);
        if change.text {
            j.set_static(&input, "outputFormat", &j.record_static(&[("type", j.string("text"))])?)?;
        }
        if change.force {
            let mut system = self.get("forcedSystem")?;
            if j.nullish(&system) {
                system = without_tools(j, &j.get_static(&input, "system")?)?;
            }
            j.set_static(&input, "system", &system)?;
        }
        if change.disable_tools {
            j.set_static(&input, "toolChoice", &j.string("none"))?;
        }
        Ok(input)
    }
    fn encoder(&self) -> JsResult<J> {
        let j = self.js;
        let cache = self.parent("host")?;
        let constructor = j.global_value("TextEncoder")?;
        if !j.equal(&j.get_static(&cache, "encoderHost")?, &constructor) {
            let encoder = j.construct(&constructor, &[])?;
            j.write_slot(&cache, "encoderHost", &constructor)?;
            j.write_slot(&cache, "encoder", &encoder)?;
            return Ok(encoder);
        }
        j.get_static(&cache, "encoder")
    }
    fn encoded_size(&self, encoder: &J::Value, input: J::Value) -> JsResult<J> {
        self.host("encodedSize", &[encoder.clone(), input])
    }
    pub(super) fn measure_request(&self, base: &J::Value) -> JsResult<J> {
        let j = self.js;
        let bytes = self.get("bytes")?;
        if j.is_undefined(&bytes) {
            return Ok(j.undefined());
        }
        let encoder = self.encoder()?;
        let copy = self.field("host", "copy")?;
        let size = |stage| {
            let encode = member(j, &encoder, "encode")?;
            let stringify = self.live_method("JSON", "stringify")?;
            let input = j.invoke(&copy, &j.undefined(), std::slice::from_ref(base))?;
            j.set_static(&input, "messages", &j.array(&[])?)?;
            let encoded = encode(&[stringify(self.stage_input(input, stage)?)?])?;
            j.get_static(&encoded, "byteLength")
        };
        j.record_static(&[
            ("bytes", bytes),
            ("standard", size(None)?),
            ("process", size(Some("process"))?),
            ("finalAnswer", size(Some("final"))?),
            ("forcedFinal", size(Some("forcedFinal"))?),
        ])
    }
    pub(super) fn program_widths(&self) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&self.get("bytes")?) {
            return j.object();
        }
        let base = self.get("base")?;
        let empty = self.host("omitTools", &[base])?;
        let limit = self.measure_request(&empty)?;
        let single = self.host("copy", &[empty])?;
        j.set_static(&single, "tools", &j.array(&[j.object()?])?)?;
        let with_one = self.measure_request(&single)?;
        let slots = self.get("byName")?;
        let pair = j.entry("schemaSlot", |j, [name, index, _]| j.array(&[name, index]))?;
        let lookup = j.new_instance("Map", &[j.call_static(&slots, "map", &[pair])?])?;
        let blank = j.entry("schemaWidth", |j, _| {
            j.record_static(&[("count", j.number(0.0)), ("bytes", j.number(0.0))])
        })?;
        let widths = j.call_static(&slots, "map", std::slice::from_ref(&blank))?;
        let fixed = j.invoke(&blank, &j.undefined(), &[])?;
        let encoder = self.encoder()?;
        iterable::for_each(j, &self.get("schemas")?, |schema| {
            let index = member(j, &lookup, "get")?(&[j.get_static(&schema, "name")?])?;
            let row = if j.is_undefined(&index) {
                fixed.clone()
            } else {
                self.index(&widths, index)?
            };
            let [count, prior] = j.read_slots(&row, ["count", "bytes"])?;
            let size = self.encoded_size(&encoder, schema)?;
            let n = |v| j.numeric(v).unwrap_or_default();
            j.write_slot(&row, "count", &j.number(n(&count) + 1.0))?;
            j.write_slot(&row, "bytes", &j.number(n(&prior) + n(&size)))
        })?;
        let width = j.record_static(&[("withOneTool", with_one), ("bySlot", widths), ("fixed", fixed)])?;
        j.record_static(&[("requestLimit", limit), ("programRequestWidth", width)])
    }
}
