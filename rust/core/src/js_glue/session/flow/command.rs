use super::drive::{Prepared, Setup};
use super::{Flow, Js, JsResult};
use crate::js_glue::{request_facts, run_effects::sources};

impl<J: Js> Flow<J> {
    fn lifecycle(&self, setup: &Setup<J::Value>) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        let lifecycle = js.get_static(&setup.state, "lifecycle")?;
        if setup.source_failed || js.is_undefined(&lifecycle) {
            return Ok(None);
        }
        let profile = &setup.profile;
        let background = js.call_static(&lifecycle, "drain", &[])?;
        let worker = if self.flag(profile, "worker")? {
            let value = js.object()?;
            js.spread(&value, js.get_static(profile, "worker")?)?;
            js.set_static(&value, "task", &js.opt_get_static(&setup.team, "lifecycleTask")?)?;
            value
        } else {
            js.undefined()
        };
        let id = js.get_static(profile, "instructionId")?;
        let run = js.get_static(&setup.state, "lifecycleRun")?;
        let once = js.truthy(&js.opt_get_static(&run, "oneShot")?);
        js.record_static(&[
            ("background", background),
            ("once", js.boolean(once)),
            ("worker", worker),
            ("conversationId", js.get_static(&setup.owner, "conversationId")?),
            ("instructions", if js.nullish(&id) { js.undefined() } else { id }),
            ("overlay", js.boolean(!js.is_undefined(&setup.instructions))),
        ])
        .map(Some)
    }
    /// The caller cut the run off before it began.
    fn aborted(&self, setup: &Setup<J::Value>) -> JsResult<J, Option<J::Value>> {
        let js = self.js;
        if !js.truthy(&js.get_static(&setup.signal, "aborted")?) {
            return Ok(None);
        }
        let code = self.h("diagnosticErrorCode", &[js.get_static(&setup.signal, "reason")?])?;
        js.record_static(&[("code", code)]).map(Some)
    }
    pub(super) fn command(
        &self,
        frame: &Prepared<J::Value>,
        (effects, callbacks): (&J::Value, J::Value),
        facts: [bool; 3],
    ) -> JsResult<J> {
        let js = self.js;
        let request = &frame.model.request;
        let run = &frame.setup.run;
        let owner = &frame.setup.owner;
        let definition = &frame.setup.definition;
        let mut fields = vec![
            ("runId", frame.setup.run_id.clone()),
            ("traceId", frame.ids.trace.clone()),
            ("reportTraceId", frame.ids.report.clone()),
        ];
        fields.extend(self.aborted(&frame.setup)?.map(|value| ("aborted", value)));
        // The fields that a run can lack.
        let mut optional = vec![
            ("input", frame.setup.input.clone()),
            ("memoryBinding", frame.extras.binding.clone()),
            ("programs", frame.extras.programs.clone()),
        ];
        if self.flag(run, "model")? {
            let route = js.record_static(&[
                ("provider", js.get_static(request, "provider")?),
                ("model", js.get_static(request, "model")?),
            ])?;
            fields.push(("route", route));
        }
        if facts == [false; 3] && js.is_undefined(&callbacks) && frame.setup.caller.is_none() {
            let [system, limit] = js.read_slots(request, ["system", "maxTokens"])?;
            fields.push(("pressure", js.record_static(&[("system", system), ("limit", limit)])?));
        }
        let publish = self.flag(run, "publish")?;
        if publish {
            if !js.nullish(&frame.setup.stream) {
                fields.push(("listens", js.boolean(true)));
            }
            let details = self.h(
                "sessionTrace",
                &[
                    definition.clone(),
                    owner.clone(),
                    request.clone(),
                    frame.model.forced.clone(),
                    frame.setup.schemas.clone(),
                ],
            )?;
            optional.push(("traceDetails", details));
        }
        // Stamp before the optional span and the source capture.
        if frame.setup.source_failed {
            fields.push(("sourceFailed", js.boolean(true)));
        }
        if !js.is_undefined(&callbacks) {
            fields.push(("callbackFacts", callbacks));
            fields.extend(self.lifecycle(&frame.setup)?.map(|value| ("lifecycle", value)));
        }
        optional.push(("modelHost", js.get_static(effects, "modelHost")?));
        fields.push(("stamp", js.call_static(effects, "stamp", &[])?));
        if publish {
            fields.push(("spanId", self.h("runSpanId", &[])?));
        }
        optional.push(("sessionSources", sources(js, facts, &frame.setup.tools)?));
        self.command_options(frame, &mut fields, &mut optional)?;
        fields.extend(optional.into_iter().filter(|(_, value)| !js.is_undefined(value)));
        js.record_static(&fields)
    }
    fn command_options(
        &self,
        frame: &Prepared<J::Value>,
        fields: &mut Vec<(&'static str, J::Value)>,
        optional: &mut Vec<(&'static str, J::Value)>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let definition = &frame.setup.definition;
        let owner = &frame.setup.owner;
        let run = &frame.setup.run;
        let request = &frame.model.request;
        if let Some(caller) = &frame.setup.caller {
            optional.push(("callerTools", js.get_static(caller, "schemas")?));
        }
        let strict = js.get_static(&frame.setup.grant, "strictInput")?;
        if js.truthy(&strict) {
            fields.push(("strictInput", strict));
        }
        let structured = ("structuredOutput", request_facts::structured(js, &frame.model.format)?);
        let flags = request_facts::tool_flags(js, [definition, &frame.setup.invocation])?;
        let on = std::iter::once(structured).chain(flags).filter(|(_, on)| *on);
        fields.extend(on.map(|(name, on)| (name, js.boolean(on))));
        let observation = &frame.extras.observation;
        if !js.is_undefined(observation) {
            let start = self.h(
                "observationStart",
                &[
                    observation.clone(),
                    js.get_static(&frame.setup.options, "observationResource")?,
                    js.get_static(definition, "id")?,
                    js.get_static(owner, "conversationId")?,
                ],
            )?;
            optional.push(("observation", start));
        }
        let limit = self.h(
            "modelRequestLimit",
            &[
                js.get_static(&frame.setup.inputs, "maxModelRequestBytes")?,
                request.clone(),
                frame.model.forced.clone(),
            ],
        )?;
        optional.push(("requestLimit", limit));
        if self.flag(run, "probeHistory")? {
            let marker = self.h(
                "historyPacketMarker",
                &[
                    js.get_static(&frame.setup.inputs, "registry")?,
                    js.get_static(request, "provider")?,
                ],
            )?;
            optional.push(("encodedHistory", marker));
        }
        Ok(())
    }
}
impl<J: Js> Flow<J> {
    pub(super) fn request_limit(&self, d: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.h(
            "modelRequestLimit",
            &[
                js.get_static(&js.get_static(d, "inputs")?, "maxModelRequestBytes")?,
                js.get_static(d, "request")?,
                js.get_static(d, "forced")?,
            ],
        )
    }
}
