//! Ownership of policy waves, around continuations and lazy tool batches.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn setup_ports(&self, plan: &super::EffectProfile) -> JsResult<J, ()> {
        let j = self.js;
        if plan.measure {
            self.put("work", &self.host("runWorkClock", &[])?)?;
        }
        let errors = j.array(&[])?;
        self.put("errors", &errors)?;
        if plan.observe {
            self.put(
                "observer",
                &self.host("runObservationEffects", &[self.direct("observation")?])?,
            )?;
        }
        let model = self.model(plan.own_context)?;
        self.put("model", &model)?;
        self.setup_logger(plan.bind_logger)?;
        let fault = self.host("toolFaultSink", &[errors])?;
        self.put("fault", &fault)?;
        let leases = self.host(
            "toolHandles",
            &[
                self.get("signal")?,
                if j.is_undefined(&self.direct("programHost")?) {
                    j.undefined()
                } else {
                    self.field("host", "programHandles")?
                },
                fault,
                self.state.clone(),
                self.bind(|s, _| s.teardown())?,
            ],
        )?;
        crate::js_glue::tool_flow::leases::open(j, &leases)?;
        self.install_capabilities(leases)
    }
    fn install_capabilities(&self, leases: J::Value) -> JsResult<J, ()> {
        let j = self.js;
        let entered = self.bind(|s, _| {
            s.put("hasEntered", &s.js.boolean(true))?;
            Ok(s.js.undefined())
        })?;
        let [timers, retire, forget] = j.read_slots(&leases, ["timers", "retireTimer", "forget"])?;
        j.extend(
            &self.state,
            &[
                ("leases", leases),
                ("failed", bind_pair!(self, failed)?),
                ("resultWave", self.bind(Self::result_wave)?),
                ("hasEntered", j.boolean(false)),
                ("remember", bind_pair!(self, checkpoint)?),
                ("entered", entered),
                ("timers", timers),
                ("retireTimer", retire),
                ("forget", forget),
            ],
        )?;
        let capabilities = self.host(
            "effectCapabilities",
            &[
                self.state.clone(),
                j.entry("run.issue", |js, [state, _, _]| Run::new(js, state).issue_capability())?,
            ],
        )?;
        let issue = j.get_static(&capabilities, "perform")?;
        j.extend(
            &self.state,
            &[("issueCapability", issue), ("capabilities", capabilities)],
        )
    }
    pub(super) fn failed(&self, [id, cause, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let fault = self.call("fault", &[cause])?;
        j.record_static(&[
            ("kind", j.string("failure")),
            ("id", id),
            ("error", j.get_static(&fault, "error")?),
            ("diagnostic", j.get_static(&fault, "diagnostic")?),
        ])
    }
    fn policy_lifecycle(&self) -> JsResult<J> {
        let j = self.js;
        if j.is_undefined(&self.direct("lifecycle")?) {
            return Ok(j.undefined());
        }
        let result = j.record_static(&[("registration", self.direct("lifecycle")?)])?;
        let identity = self.direct("lifecycleIdentity")?;
        if j.nullish(&identity) {
            for k in ["conversationId", "runId"] {
                j.extend(&result, &[(k, self.direct(k)?)])?;
            }
        } else {
            j.spread(&result, identity)?;
        }
        Ok(result)
    }
    fn checkpoint(&self, [id, snapshot, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.truthy(&self.field("leases", "programs")?) {
            j.set_static(&self.lease("capability", &[id])?, "checkpoint", &snapshot)?;
        }
        Ok(j.undefined())
    }
    fn result_wave(&self, [wave, payload, signal, _]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let handle = std::cell::Cell::new(0.0);
        let next = j.function(move |_| {
            let n = handle.get();
            handle.set(n + 1.0);
            Ok(j.number(n))
        })?;
        super::super::hooks::wave(
            j,
            &j.array(&[
                j.undefined(),
                self.parent("direct")?,
                wave,
                payload,
                signal,
                next,
                self.field("host", "performLifecycleWave")?,
            ])?,
        )
    }
    pub(super) fn close_ports(&self, _: Args<J>) -> JsResult<J> {
        self.host(
            "releaseEffects",
            &[
                self.get("capabilities")?,
                self.get("leases")?,
                self.get("model")?,
                bind_pair!(self, drain_tools)?,
                bind_pair!(self, dispose_tools)?,
                self.opt("policy", "port")?,
                self.bind(|s, _| {
                    let reason = s.field("signal", "reason")?;
                    if s.js.nullish(&reason) {
                        s.js.call_static(&s.get("errors")?, "at", &[s.js.number(-1.0)])
                    } else {
                        Ok(reason)
                    }
                })?,
                self.bind(|s, _| s.close_around())?,
            ],
        )
    }
    pub(super) fn close_policy(&self) -> JsResult<J, ()> {
        let j = self.js;
        let active = self.get("policy")?;
        if !j.is_undefined(&active) {
            j.call_static(
                &j.get_static(&active, "port")?,
                "close",
                &[j.new_instance("Error", &[j.string("Tool policy is complete")])?],
            )?;
        }
        Ok(())
    }
    fn approval_binding(&self) -> JsResult<J> {
        let j = self.js;
        let direct = self.parent("direct")?;
        if j.is_undefined(&j.opt_get_static(&direct, "approvals")?) {
            return Ok(j.undefined());
        }
        let [approvals, run, conversation] = j.read_slots(&direct, ["approvals", "runId", "conversationId"])?;
        self.child(&[
            ("approvals", approvals),
            ("runId", run),
            ("conversationId", conversation),
        ])?
        .bind(|s, [call, reason, ..]| {
            let j = s.js;
            let [id, name, args, turn, step, signal] =
                j.read_slots(&call, ["callId", "toolName", "args", "turn", "step", "signal"])?;
            let input = j.record_static(&[
                ("callId", id),
                ("toolName", name),
                ("args", args),
                ("turn", turn),
                ("step", step),
                ("runId", s.get("runId")?),
                ("conversationId", s.get("conversationId")?),
            ])?;
            if !j.is_undefined(&reason) {
                j.write_slot(&input, "reason", &reason)?;
            }
            let request = s.host("createApprovalRequest", &[input])?;
            // run-effect-lifetime.ts:55 approvalBinding
            let pending = j.call_labeled(
                &s.get("approvals")?,
                ("request", "approvals.request"),
                &[request.clone(), signal],
            )?;
            j.record_static(&[("request", request), ("pending", pending)])
        })
    }
    pub(super) fn open_policy(&self, slot: J::Value) -> JsResult<J> {
        let j = self.js;
        if j.equal(&self.opt("policy", "slot")?, &slot) {
            return self.field("policy", "port");
        }
        self.close_policy()?;
        let policies = self.policies()?;
        let data = j.record_static(&[
            ("lifecycle", self.policy_lifecycle()?),
            ("approve", self.approval_binding()?),
            (
                "context",
                self.bind(|s, [id, ..]| s.js.get_static(&s.lease("capability", &[id])?, "context"))?,
            ),
            ("replace", bind_pair!(self, replace)?),
            (
                "error",
                self.bind(|s, [e, ..]| {
                    let index = s.js.call_static(&s.get("errors")?, "push", &[e])?;
                    Ok(s.js.number(s.js.numeric(&index).unwrap_or_default() - 1.0))
                })?,
            ),
            ("getError", bind_pair!(self, error_at)?),
        ])?;
        let timer = j.call_static(&self.field("leases", "timers")?, "has", std::slice::from_ref(&slot))?;
        let port = self.host("toolPolicyPort", &[policies, data, timer])?;
        // Until the policy wave closes the next capability must enter the
        // policy-aware dispatcher, even on a single model request.
        self.put("issueCapability", &self.get("perform")?)?;
        self.put("policy", &j.record_static(&[("slot", slot), ("port", port.clone())])?)?;
        Ok(port)
    }
    pub(super) fn error_at(&self, [id, ..]: Args<J>) -> JsResult<J> {
        self.index(&self.get("errors")?, id)
    }
    pub(super) fn index(&self, obj: &J::Value, key: J::Value) -> JsResult<J> {
        self.js
            .call_static(&self.js.global_value("Reflect")?, "get", &[obj.clone(), key])
    }
    fn replace(&self, [id, input, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let cap = self.lease("capability", &[id])?;
        let tool = j.get_static(&cap, "tool")?;
        let context = j.get_static(&cap, "context")?;
        let slot = j.get_static(&cap, "slot")?;
        let args = if j.is_undefined(&j.get_static(&j.get_static(&tool, "tool")?, "parse")?) {
            input
        } else {
            // int32y run-effect-ports.ts:55
            j.call_labeled(&j.get_static(&tool, "tool")?, ("parse", "tool.tool.parse"), &[input])?
        };
        self.lease(
            "store",
            &[j.record_static(&[
                ("slot", slot),
                ("tool", self.copy(tool, &[("args", args.clone())])?),
                ("context", self.copy(context, &[("args", args)])?),
            ])?],
        )
    }
}
