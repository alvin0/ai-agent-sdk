use super::{Js, JsResult, Pipeline, Scope, classify, overlay};
use crate::{js_glue::callback::bind_callback, permission::ApprovalPolicy};

impl<J: Js> Pipeline<J> {
    pub(super) async fn approve_call(&self, scope: &Scope<J>, prepared: &J::Value, decision: &J::Value) -> JsResult<J> {
        let js = self.js;
        let options = js.get(prepared, "options")?;
        let broker = js.get(&options, "approvals")?;
        if js.is_undefined(&broker) {
            let reason = js.get(decision, "reason")?;
            let reason = if js.nullish(&reason) {
                js.string("this tool requires approval, and no approver is configured")
            } else {
                reason
            };
            return self.final_result(self.failure(reason, "TOOL_DENIED")?);
        }
        let request = self.approval_request(prepared, decision)?;
        let answer = self.await_approval(scope, prepared, (broker, request)).await?;
        match classify(js, answer) {
            ApprovalPolicy::Allow => Ok(js.undefined()),
            ApprovalPolicy::Abort => Err(self.fatal(
                js.string("the turn was withdrawn while awaiting approval"),
                "TOOL_ABORTED",
            )?),
            ApprovalPolicy::Deny => {
                let reason = js.get(decision, "reason")?;
                let reason = if js.nullish(&reason) {
                    self.concat(
                        "the call to \"",
                        js.get(&js.get(prepared, "context")?, "toolName")?,
                        "\" was not approved",
                    )?
                } else {
                    reason
                };
                self.final_result(self.failure(reason, "TOOL_DENIED")?)
            }
            ApprovalPolicy::Invalid => {
                Err(self.fatal(js.string("invalid approval decision"), "INVALID_APPROVAL_DECISION")?)
            }
        }
    }

    fn approval_request(&self, prepared: &J::Value, decision: &J::Value) -> JsResult<J> {
        let js = self.js;
        let request = overlay(js, js.get(&js.get(prepared, "options")?, "position")?, &[])?;
        for field in ["callId", "toolName", "args", "turn", "step"] {
            js.set(&request, field, &js.get(&js.get(prepared, "context")?, field)?)?;
        }
        if !js.is_undefined(&js.get(decision, "reason")?) {
            js.set(&request, "reason", &js.get(decision, "reason")?)?;
        }
        self.hook("createApprovalRequest", &[request])
    }

    async fn await_approval(
        &self,
        scope: &Scope<J>,
        prepared: &J::Value,
        (broker, request): (J::Value, J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let publication = js.new_instance("AbortController", &[])?;
        let signal = js.combine_abort_signals(&[
            js.get(&js.get(prepared, "context")?, "signal")?,
            js.get(&publication, "signal")?,
        ])?;
        let data = js.record(&[
            ("broker", broker),
            ("request", request.clone()),
            ("signal", signal),
            ("threw", js.boolean(false)),
        ])?;
        let invoke = bind_callback(js, &data, move |[data, _, _]| {
            let result = js.call(
                &js.get(&data, "broker")?,
                "request",
                &[js.get(&data, "request")?, js.get(&data, "signal")?],
            );
            result.or_else(|error| {
                let error = js.caught(error)?;
                js.set(&data, "threw", &js.boolean(true))?;
                Err(js.throw(error))
            })
        })?;
        let pending = self.hook("toolCallback", &[js.string("approve"), invoke])?;
        if js.truthy(&js.get(&data, "threw")?) {
            return scope.wait_result(Ok(pending)).await;
        }
        let ignore = js.function(move |_| Ok(js.undefined()))?;
        js.call(&pending, "catch", std::slice::from_ref(&ignore))?;
        let options = js.get(prepared, "options")?;
        let published = scope
            .wait_result(js.opt_call(&options, "onApprovalRequest", &[request]))
            .await;
        if let Err(error) = published {
            let error = js.caught(error)?;
            js.call(&publication, "abort", std::slice::from_ref(&error))?;
            scope.wait_result(js.call(&pending, "catch", &[ignore])).await?;
            js.opt_call(
                &js.get(prepared, "options")?,
                "onApprovalSettled",
                &[js.string("error"), error.clone()],
            )?;
            return Err(js.throw(error));
        }
        self.settle_approval(scope, prepared, pending).await
    }

    async fn settle_approval(&self, scope: &Scope<J>, prepared: &J::Value, pending: J::Value) -> JsResult<J> {
        let js = self.js;
        let result = async {
            let answer = scope.wait_result(Ok(pending)).await?;
            self.approval_settled(prepared, js.equal(&answer, &js.string("abort")), None)?;
            Ok(answer)
        }
        .await;
        match result {
            Ok(answer) => Ok(answer),
            Err(error) => {
                let error = js.caught(error)?;
                self.approval_settled(prepared, false, Some(error.clone()))?;
                Err(js.throw(error))
            }
        }
    }

    fn approval_settled(
        &self,
        prepared: &J::Value,
        aborted_by_broker: bool,
        error: Option<J::Value>,
    ) -> JsResult<J, ()> {
        let js = self.js;
        let options = js.get(prepared, "options")?;
        let callback = js.get(&options, "onApprovalSettled")?;
        if js.nullish(&callback) {
            return Ok(());
        }
        let aborted = aborted_by_broker || self.aborted(&js.get(&js.get(prepared, "context")?, "signal")?)?;
        let status = if aborted {
            "aborted"
        } else if error.is_some() {
            "error"
        } else {
            "success"
        };
        let mut args = vec![js.string(status)];
        args.extend(error);
        js.invoke(&callback, &options, &args)?;
        Ok(())
    }
}
