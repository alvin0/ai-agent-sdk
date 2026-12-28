//! Ownership of policy waves, around continuations and lazy tool batches.
use super::{Args, Js, JsResult, Run};
impl<J: Js> Run<J> {
    pub(super) fn setup_ports(&self, plan: &super::EffectProfile) -> JsResult<J, ()> {
        let j = self.js;
        self.bind_methods()?;
        if plan.measure {
            self.put("work", &self.host("runWorkClock", &[])?)?;
        }
        if plan.observe {
            self.put(
                "observer",
                &self.host("runObservationEffects", &[self.direct("observation")?])?,
            )?;
        }
        // Stop read-ahead at an unfamiliar discriminant so the engine can reject it first.
        let batch = j.number(f64::from(plan.batch));
        let batch = if plan.batch > 1 {
            // Completed blocks remain live through the following read.
            let ahead = if plan.progress.is_some() {
                "block-end usage finish"
            } else {
                concat!(
                    "block-start text-delta reasoning-delta image-delta tool-call-delta ",
                    "block-end usage usage-progress finish"
                )
            };
            j.record_static(&[("size", batch), ("ahead", j.string(ahead))])?
        } else {
            batch
        };
        self.host(
            "openRun",
            &[
                self.state.clone(),
                j.boolean(plan.own_context),
                batch,
                super::progress(j, plan),
            ],
        )?;
        if plan.bind_logger {
            self.setup_logger()?;
        }
        let [retire, forget] = crate::js_glue::tool_flow::leases::entries(j)?;
        let issue = j.entry("run.issue", |js, [state, _, _]| Run::new(js, state).issue_capability())?;
        self.host(
            "openTools",
            &[self.state.clone(), j.boolean(plan.programs), retire, forget, issue],
        )?;
        Ok(())
    }
    pub(super) fn entered(&self, _: Args<J>) -> JsResult<J> {
        self.put("hasEntered", &self.js.boolean(true))?;
        Ok(self.js.undefined())
    }
    pub(super) fn failed(&self, [id, cause, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        let host = self.field("leases", "executionHost")?;
        let failure = crate::js_glue::tool_flow::ending(j, [self.get("errors")?, cause, host])?;
        j.extend(&failure, &[("kind", j.string("failure")), ("id", id)])?;
        Ok(failure)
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
    pub(super) fn checkpoint(&self, [id, snapshot, ..]: Args<J>) -> JsResult<J> {
        let j = self.js;
        if j.truthy(&self.field("leases", "programs")?) {
            j.set_static(&self.lease("capability", &[id])?, "checkpoint", &snapshot)?;
        }
        Ok(j.undefined())
    }
    pub(super) fn result_wave(&self, [wave, payload, signal, _]: Args<J>) -> JsResult<J> {
        let j = self.js;
        j.write_slot(&self.get("marks")?, "reached", &j.boolean(true))?;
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
        self.host("releaseRun", std::slice::from_ref(&self.state))
    }
    pub(super) fn close_reason(&self, _: Args<J>) -> JsResult<J> {
        let reason = self.field("signal", "reason")?;
        if self.js.nullish(&reason) {
            self.js.call_static(&self.get("errors")?, "at", &[self.js.number(-1.0)])
        } else {
            Ok(reason)
        }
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
            ])?;
            j.copy_defined(&input, &s.state, &["runId", "conversationId"])?;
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
            ("fault", self.get("fault")?),
            ("getError", bind_pair!(self, error_at)?),
        ])?;
        let port = self.host("toolPolicyPort", &[policies, data])?;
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
