use super::drive::{Prepared, Setup};
use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    fn lifecycle(&self, setup: &Setup<J::Value>) -> JsResult<J> {
        let js = self.js;
        let lifecycle = js.get_static(&setup.state, "lifecycle")?;
        if js.is_undefined(&lifecycle) {
            return Ok(js.undefined());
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
        js.record_static(&[
            ("background", background),
            ("worker", worker),
            ("conversationId", js.get_static(&setup.owner, "conversationId")?),
            ("instructions", if js.nullish(&id) { js.undefined() } else { id }),
            ("overlay", js.boolean(!js.is_undefined(&setup.instructions))),
        ])
    }
    pub(super) fn command(&self, frame: &Prepared<J::Value>, effects: &J::Value, slots: &J::Value) -> JsResult<J> {
        let js = self.js;
        let request = &frame.model.request;
        let run = &frame.setup.run;
        let owner = &frame.setup.owner;
        let definition = &frame.setup.definition;
        let route = if self.flag(run, "model")? {
            js.record_static(&[
                ("provider", js.get_static(request, "provider")?),
                ("model", js.get_static(request, "model")?),
            ])?
        } else {
            js.undefined()
        };
        let publish = self.flag(run, "publish")?;
        let details = if publish {
            self.h(
                "sessionTrace",
                &[
                    definition.clone(),
                    owner.clone(),
                    request.clone(),
                    frame.model.forced.clone(),
                    frame.setup.schemas.clone(),
                ],
            )?
        } else {
            js.undefined()
        };
        // Stamp before the optional span and the source capture.
        let lifecycle = self.lifecycle(&frame.setup)?;
        let command = js.record_static(&[
            ("modelHost", js.get_static(effects, "modelHost")?),
            ("input", frame.setup.input.clone()),
            ("runId", frame.setup.run_id.clone()),
            ("traceId", frame.ids.trace.clone()),
            ("reportTraceId", frame.ids.report.clone()),
            ("lifecycle", lifecycle),
            ("stamp", js.call_static(effects, "stamp", &[])?),
            (
                "spanId",
                if publish {
                    self.h("runSpanId", &[])?
                } else {
                    js.undefined()
                },
            ),
            ("route", route),
            ("traceDetails", details),
            ("memoryBinding", frame.extras.binding.clone()),
            (
                "sessionSources",
                self.h("sessionSources", &[slots.clone(), frame.setup.tools.clone()])?,
            ),
            ("programs", frame.extras.programs.clone()),
        ])?;
        self.command_options(frame, command)
    }
    fn command_options(&self, frame: &Prepared<J::Value>, command: J::Value) -> JsResult<J, J::Value> {
        let js = self.js;
        let definition = &frame.setup.definition;
        let owner = &frame.setup.owner;
        let run = &frame.setup.run;
        let request = &frame.model.request;
        let strict = js.get_static(&frame.setup.grant, "strictInput")?;
        if js.truthy(&strict) {
            js.set_static(&command, "strictInput", &strict)?;
        }
        let flags = self.h(
            "sessionFlags",
            &[
                definition.clone(),
                frame.setup.invocation.clone(),
                frame.model.format.clone(),
            ],
        )?;
        js.call_static(&js.global_value("Object")?, "assign", &[command.clone(), flags])?;
        let observation = frame.extras.observation.clone();
        let start = if js.is_undefined(&observation) {
            js.undefined()
        } else {
            self.h(
                "observationStart",
                &[
                    observation,
                    js.get_static(&frame.setup.options, "observationResource")?,
                    js.get_static(definition, "id")?,
                    js.get_static(owner, "conversationId")?,
                ],
            )?
        };
        js.set_static(&command, "observation", &start)?;
        js.set_static(
            &command,
            "requestLimit",
            &self.h(
                "modelRequestLimit",
                &[
                    js.get_static(&frame.setup.inputs, "maxModelRequestBytes")?,
                    request.clone(),
                    frame.model.forced.clone(),
                ],
            )?,
        )?;
        let history = if self.flag(run, "probeHistory")? {
            self.h(
                "historyPacketMarker",
                &[
                    js.get_static(&frame.setup.inputs, "registry")?,
                    js.get_static(request, "provider")?,
                ],
            )?
        } else {
            js.undefined()
        };
        js.set_static(&command, "encodedHistory", &history)?;
        Ok(command)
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
