use super::{Flow, Js, JsResult, promise};
use crate::js_glue::run_effects::compact::Compaction;
use std::slice::from_ref;

impl<J: Js> Flow<J> {
    pub(super) fn worker_layout(&self, slots: &J::Value, programs: &J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let provider = js.opt_get_static(programs, "roleProgram")?;
        if !js.is_undefined(&provider) {
            let after = js.get_static(slots, "trailingSchemas")?;
            let layout = js.record_static(&[("after", after), ("provider", provider)])?;
            js.set_static(slots, "trailingSchemas", &layout)?;
        }
        Ok(())
    }

    pub(super) fn worker_identity(&self, driver: &J::Value) -> JsResult<J> {
        let js = self.js;
        let ids = js.get_static(driver, "first")?;
        if js.nullish(&ids) {
            return self.h("memberIdentity", &[]);
        }
        js.set_static(driver, "first", &js.undefined())?;
        Ok(ids)
    }
    pub(super) fn worker_event(&self, cell: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let name = js.get_static(&js.get_static(cell, "member")?, "name")?;
        let event = js.get_static(cell, "event")?;
        js.invoke(
            &event,
            &js.undefined(),
            &[name, args.first().cloned().unwrap_or_else(|| js.undefined())],
        )
        .or_else(|e| js.member_failure(&event, "onEvent", e))
    }
    pub(super) fn worker_control(&self, cell: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let name = js.get_static(&js.get_static(cell, "member")?, "name")?;
        let caller = self.caller_tool(&js.get_static(cell, "caller")?, args)?;
        crate::team::worker_launch::control(caller, || {
            let tools = js.invoke(&js.get_static(cell, "controls")?, &js.undefined(), &[name])?;
            self.h(
                "findTool",
                &[tools, args.first().cloned().unwrap_or_else(|| js.undefined())],
            )
        })
    }
    pub(super) fn worker_data(&self, cell: &J::Value) -> JsResult<J> {
        let js = self.js;
        let data = js.get_static(cell, "data")?;
        if !js.nullish(&data) {
            return Ok(data);
        }
        let data = js.call_labeled(&js.get_static(cell, "transport")?, ("data", "transport.data"), &[])?;
        js.set_static(cell, "data", &data)?;
        Ok(data)
    }
    pub(super) fn worker_program(&self, cell: &J::Value) -> JsResult<J> {
        let js = self.js;
        js.record_static(&[
            ("question", js.get_static(cell, "question")?),
            ("binding", self.worker_data(cell)?),
            ("generation", self.h("programGenerations", &[])?),
            (
                "source",
                self.bind(cell, |flow, c, a| {
                    flow.h(
                        "findTool",
                        &[
                            flow.js.get_static(c, "callable")?,
                            a.first().cloned().unwrap_or_else(|| flow.js.undefined()),
                        ],
                    )
                })?,
            ),
        ])
    }
    fn worker_mode(&self, _: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let tool = args.first().cloned().unwrap_or_else(|| js.undefined());
        let safe = js.opt_call_labeled(
            &tool,
            ("isConcurrencySafe", "tool.isConcurrencySafe"),
            &[args.get(1).cloned().unwrap_or_else(|| js.undefined())],
        )?;
        self.h("agentPolicy", &[js.string("teamPortFacadeMode"), safe])
    }
    pub(super) fn worker_catalog(&self, c: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [tools, schemas, all, owner, question, surface, request] = js.read_slots(
            c,
            [
                "callable", "tools", "schemas", "owner", "question", "surface", "request",
            ],
        )?;
        let base = js.record_static(&[
            ("tools", self.h("snapshot", from_ref(&tools))?),
            ("schemas", schemas),
            ("allSchemas", all.clone()),
            ("mode", self.bind(c, Self::worker_mode)?),
        ])?;
        let limit = js.get_static(&js.get_static(&owner, "runtimeLimits")?, "maxModelRequestBytes")?;
        let questions = if js.is_undefined(&question) {
            js.array(&[])?
        } else {
            js.array(&[question])?
        };
        let groups = js.record_static(&[("chosen", tools), ("question", questions)])?;
        let names = self.h("toolNames", &[js.get_static(&surface, "question")?, groups])?;
        let widths = self.h("programRequestWidths", &[limit, request, all, names, js.undefined()])?;
        self.h("combine", &[base, widths])
    }
    pub(super) fn worker_limit(&self, driver: &J::Value, request: &J::Value) -> JsResult<J> {
        let js = self.js;
        let bytes = js.get_static(driver, "requestBytes")?;
        if js.nullish(&bytes) {
            return Ok(js.undefined());
        }
        self.h("modelRequestLimit", &[bytes, request.clone(), js.undefined()])
    }
    pub(super) fn discover_worker(&self, c: &J::Value, _: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let flow = Self {
            js,
            host: self.host.clone(),
            runtime: self.runtime.clone(),
        };
        let c = c.clone();
        promise(js, move |job| async move {
            let [owner, signal, transport, driver, request] =
                js.read_slots(&c, ["owner", "signal", "transport", "driver", "request"])?;
            job.wait_result(Ok(flow.discover_skills(&owner, [signal, js.undefined()])?))
                .await?;
            js.set_static(
                &request,
                "system",
                &flow.worker_system(&owner, &flow.profile(&owner)?, (&transport, &driver))?,
            )?;
            js.record_static(&[("requestLimit", flow.worker_limit(&driver, &request)?)])
        })
    }
    pub(super) fn maintain_worker(&self, c: &J::Value, args: &[J::Value]) -> JsResult<J> {
        let js = self.js;
        let [owner, compaction, signal, tools, transport] =
            js.read_slots(c, ["owner", "compaction", "signal", "tools", "transport"])?;
        let data = self.worker_data(c)?;
        let arg = |i: usize| args.get(i).cloned().unwrap_or_else(|| js.undefined());
        let params = js.record_static(&[
            ("trigger", arg(0)),
            ("tools", if js.is_undefined(&arg(2)) { tools } else { arg(2) }),
            ("additionalInstructions", js.get_static(&transport, "instructions")?),
            ("effects", arg(1)),
        ])?;
        let compaction = Compaction {
            api: self.host.clone(),
            owner,
            engine: data,
            invocation: js.object()?,
            policy: compaction,
            memo: self.model_memo(c)?,
        };
        compaction.maintain(js, signal, params)
    }
}
