use super::drive::Prepared;
use super::{Flow, Js, JsResult};

impl<J: Js> Flow<J> {
    fn lifecycle(&self, d: &J::Value, frame: &Prepared<J::Value>) -> JsResult<J> {
        let js = self.js;
        let state = &frame.setup.state;
        if js.is_undefined(&js.get(state, "lifecycle")?) {
            return Ok(js.undefined());
        }
        let profile = &frame.setup.profile;
        let background = js.call(&js.get(state, "lifecycle")?, "drain", &[])?;
        let worker = if self.flag(profile, "worker")? {
            let value = js.object()?;
            js.spread(&value, js.get(profile, "worker")?)?;
            js.set(&value, "task", &js.opt_get(&js.get(d, "team")?, "lifecycleTask")?)?;
            value
        } else {
            js.undefined()
        };
        let id = js.get(profile, "instructionId")?;
        js.record(&[
            ("background", background),
            ("worker", worker),
            ("conversationId", js.get(&frame.setup.owner, "conversationId")?),
            ("instructions", if js.nullish(&id) { js.undefined() } else { id }),
            ("overlay", js.boolean(!js.is_undefined(&js.get(d, "instructions")?))),
        ])
    }
    pub(super) fn command(&self, d: &J::Value, frame: &Prepared<J::Value>, slots: &J::Value) -> JsResult<J> {
        let js = self.js;
        let request = &frame.model.request;
        let run = &frame.setup.run;
        let owner = &frame.setup.owner;
        let definition = &frame.setup.definition;
        let route = if self.flag(run, "model")? {
            js.record(&[
                ("provider", js.get(request, "provider")?),
                ("model", js.get(request, "model")?),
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
                    js.get(d, "schemas")?,
                ],
            )?
        } else {
            js.undefined()
        };
        // Stamp before the optional span and the source capture.
        let lifecycle = self.lifecycle(d, frame)?;
        let effects = js.get(d, "effects")?;
        let ids = js.get(d, "ids")?;
        let command = js.record(&[
            ("modelHost", js.get(&effects, "modelHost")?),
            ("input", js.get(d, "input")?),
            ("runId", js.get(d, "runId")?),
            ("traceId", js.get(&ids, "traceId")?),
            ("reportTraceId", js.get(&ids, "reportTraceId")?),
            ("lifecycle", lifecycle),
            ("stamp", js.call(&effects, "stamp", &[])?),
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
                self.h("sessionSources", &[slots.clone(), js.get(d, "tools")?])?,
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
        let strict = js.get(&frame.setup.grant, "strictInput")?;
        if js.truthy(&strict) {
            js.set(&command, "strictInput", &strict)?;
        }
        let flags = self.h(
            "sessionFlags",
            &[
                definition.clone(),
                frame.setup.invocation.clone(),
                frame.model.format.clone(),
            ],
        )?;
        js.call(&js.global_value("Object")?, "assign", &[command.clone(), flags])?;
        let observation = frame.extras.observation.clone();
        let start = if js.is_undefined(&observation) {
            js.undefined()
        } else {
            self.h(
                "observationStart",
                &[
                    observation,
                    js.get(&frame.setup.options, "observationResource")?,
                    js.get(definition, "id")?,
                    js.get(owner, "conversationId")?,
                ],
            )?
        };
        js.set(&command, "observation", &start)?;
        js.set(
            &command,
            "requestLimit",
            &self.h(
                "modelRequestLimit",
                &[
                    js.get(&frame.setup.inputs, "maxModelRequestBytes")?,
                    request.clone(),
                    frame.model.forced.clone(),
                ],
            )?,
        )?;
        let history = if self.flag(run, "probeHistory")? {
            self.h(
                "historyPacketMarker",
                &[js.get(&frame.setup.inputs, "registry")?, js.get(request, "provider")?],
            )?
        } else {
            js.undefined()
        };
        js.set(&command, "encodedHistory", &history)?;
        Ok(command)
    }
}
impl<J: Js> Flow<J> {
    pub(super) fn request_limit(&self, d: &J::Value) -> JsResult<J> {
        let js = self.js;
        self.h(
            "modelRequestLimit",
            &[
                js.get(&js.get(d, "inputs")?, "maxModelRequestBytes")?,
                js.get(d, "request")?,
                js.get(d, "forced")?,
            ],
        )
    }
}
