mod broker;
use crate::permission::grant::{self, Grant, Ruling};

use super::{Js, JsResult, Pipeline, overlay};
use crate::{
    js_glue::{
        callback::bind_callback,
        promise::{Scope, promise},
    },
    permission::{ApprovalPolicy, PreToolPolicy, approval_policy, pre_tool_policy},
};

pub(in crate::js_glue::agent) fn approve_call<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let pipeline = Pipeline { js, hooks };
    let prepared = js.get(args, "0")?;
    let decision = js.get(args, "1")?;
    promise(js, |scope| async move {
        pipeline.approve_call(&scope, &prepared, &decision).await
    })
}

pub(super) struct Authorization<'a, J: Js> {
    pipeline: &'a Pipeline<J>,
    state: J::Value,
    policies: J::Value,
}

impl<'a, J: Js> Authorization<'a, J> {
    pub(super) fn new(pipeline: &'a Pipeline<J>, prepared: &J::Value) -> JsResult<J, Self> {
        let js = pipeline.js;
        let context = js.get(prepared, "context")?;
        let policies = js.get(&js.get(prepared, "options")?, "interceptors")?;
        Ok(Self {
            pipeline,
            state: js.record(&[("context", context), ("invalid", js.undefined())])?,
            policies: if js.nullish(&policies) {
                js.array(&[])?
            } else {
                policies
            },
        })
    }

    pub(super) fn context(&self) -> JsResult<J> {
        self.pipeline.js.get(&self.state, "context")
    }

    pub(super) async fn evaluate(&self, scope: &Scope<J>, prepared: &J::Value) -> JsResult<J> {
        let js = self.pipeline.js;
        let decision = self.decide(scope, false).await?;
        if !js.is_undefined(&js.get(&self.state, "invalid")?) {
            return self.invalid_arguments();
        }
        if self.matches(&decision, PreToolPolicy::Deny)? {
            return self.denied_decision(scope, &decision).await;
        }
        if self.matches(&decision, PreToolPolicy::Ask)? {
            return self.approve(scope, prepared, decision).await;
        }
        Ok(js.undefined())
    }

    async fn decide(&self, scope: &Scope<J>, review: bool) -> JsResult<J> {
        let js = self.pipeline.js;
        let terminal = js.function(move |_| resolved_verdict(js, "allow", None))?;
        let mut next = terminal;
        let mut index = js.numeric(&js.get(&self.policies, "length")?).unwrap_or_default();
        while index > 0.0 {
            index -= 1.0;
            let policy = js.get(&self.policies, &index.to_string())?;
            if js.is_undefined(&policy) || js.is_undefined(&js.get(&policy, "before")?) {
                continue;
            }
            let bound = js.record(&[("policy", policy), ("state", self.state.clone()), ("next", next)])?;
            next = bind_callback(js, &bound, move |[bound, _, _]| before(js, &bound, review))?;
        }
        let decision = js.invoke(&next, &js.undefined(), &[])?;
        scope.wait_result(Ok(decision)).await
    }

    fn matches(&self, decision: &J::Value, expected: PreToolPolicy) -> JsResult<J, bool> {
        let js = self.pipeline.js;
        let kind = js.get(decision, "kind")?;
        Ok(pre_tool_policy(&js.text(&kind).unwrap_or_default()) == expected)
    }

    fn invalid_arguments(&self) -> JsResult<J> {
        let js = self.pipeline.js;
        let message = self
            .pipeline
            .concat("invalid arguments: ", js.get(&self.state, "invalid")?, "")?;
        self.pipeline
            .final_result(self.pipeline.failure(message, "INVALID_ARGUMENTS")?)
    }

    async fn denied_decision(&self, scope: &Scope<J>, decision: &J::Value) -> JsResult<J> {
        let js = self.pipeline.js;
        let reason = js.get(decision, "reason")?;
        let by = js.get(decision, "by")?;
        let by = if js.nullish(&by) { js.string("interceptor") } else { by };
        self.deny(scope, reason, by).await
    }

    async fn deny(&self, scope: &Scope<J>, reason: J::Value, by: J::Value) -> JsResult<J> {
        let js = self.pipeline.js;
        let by = if js.is_undefined(&by) {
            js.string("interceptor")
        } else {
            by
        };
        let reason = if js.nullish(&reason) {
            js.string(grant::denied_by_hook(js.equal(&by, &js.string("hook"))))
        } else {
            reason
        };
        let iter = super::super::sync_iterator(js, &self.policies)?;
        let next = js.get(&iter, "next")?;
        while let Some(policy) = next_policy(js, &iter, &next)? {
            let delivered = self.notify_denied(scope, &policy, (&reason, &by)).await;
            if let Err(error) = delivered {
                let original = js.caught(error)?;
                super::super::close_iterator(js, &iter);
                return Err(js.throw(original));
            }
        }
        self.pipeline
            .final_result(self.pipeline.failure(reason, "TOOL_DENIED")?)
    }

    async fn notify_denied(
        &self,
        scope: &Scope<J>,
        policy: &J::Value,
        (reason, by): (&J::Value, &J::Value),
    ) -> JsResult<J, ()> {
        let js = self.pipeline.js;
        if !js.is_undefined(&js.get(policy, "denied")?) {
            let callback = js.get(policy, "denied")?;
            scope
                .wait_result(js.invoke(&callback, policy, &[self.context()?, reason.clone(), by.clone()]))
                .await?;
        }
        Ok(())
    }

    async fn approve(&self, scope: &Scope<J>, prepared: &J::Value, decision: J::Value) -> JsResult<J> {
        let js = self.pipeline.js;
        let mut allowed = Grant::default();
        let iter = super::super::sync_iterator(js, &self.policies)?;
        let next = js.get(&iter, "next")?;
        while let Some(policy) = next_policy(js, &iter, &next)? {
            let result = self.permission(scope, (&decision, &policy), &mut allowed).await;
            match result {
                Ok(value) if js.is_undefined(&value) => {}
                Ok(value) => {
                    js.opt_call(&iter, "return", &[])?;
                    return Ok(value);
                }
                Err(error) => {
                    let original = js.caught(error)?;
                    super::super::close_iterator(js, &iter);
                    return Err(js.throw(original));
                }
            }
        }
        if allowed.allowed() {
            return Ok(js.undefined());
        }
        self.approve_with_broker(scope, prepared, &decision).await
    }

    async fn permission(
        &self,
        scope: &Scope<J>,
        (decision, policy): (&J::Value, &J::Value),
        allowed: &mut Grant,
    ) -> JsResult<J> {
        let js = self.pipeline.js;
        if js.is_undefined(&js.get(policy, "permission")?) {
            return Ok(js.undefined());
        }
        let permission = js.get(policy, "permission")?;
        let answer = scope
            .wait_result(js.invoke(&permission, policy, &[self.context()?, js.get(decision, "reason")?]))
            .await?;
        let read = || -> JsResult<J, ApprovalPolicy> { Ok(classify(js, js.get(&answer, "decision")?)) };
        let revised = || {
            let args = js.get(&answer, "updatedArgs")?;
            Ok((!js.is_undefined(&args)).then_some(()))
        };
        match allowed.consider(read, revised)? {
            Ruling::Deny => {
                self.deny(scope, js.get(&answer, "reason")?, js.get(&answer, "by")?)
                    .await
            }
            Ruling::Abort => {
                let reason = js.get(&answer, "reason")?;
                let reason = if js.nullish(&reason) {
                    js.string(grant::CANCELLED)
                } else {
                    reason
                };
                Err(self.pipeline.fatal(reason, "TOOL_ABORTED")?)
            }
            Ruling::Review(()) => {
                replace_args(js, &self.state, js.get(&answer, "updatedArgs")?)?;
                if !js.is_undefined(&js.get(&self.state, "invalid")?) {
                    return self.invalid_arguments();
                }
                let reviewed = self.decide(scope, true).await?;
                if self.matches(&reviewed, PreToolPolicy::Deny)? {
                    return self.denied_decision(scope, &reviewed).await;
                }
                allowed.confirm(read()?);
                Ok(js.undefined())
            }
            Ruling::Continue => Ok(js.undefined()),
        }
    }

    async fn approve_with_broker(&self, scope: &Scope<J>, prepared: &J::Value, decision: &J::Value) -> JsResult<J> {
        let js = self.pipeline.js;
        let prepared = overlay(js, prepared.clone(), &[("context", self.context()?)])?;
        let final_result = self.pipeline.approve_call(scope, &prepared, decision).await?;
        let result = js.opt_get(&final_result, "result")?;
        if js.truthy(&js.opt_get(&result, "isError")?) {
            let has_denied =
                js.function(move |[policy, _, _]| Ok(js.boolean(!js.is_undefined(&js.get(&policy, "denied")?))))?;
            if js.truthy(&js.call(&self.policies, "some", &[has_denied])?) {
                return self
                    .deny(
                        scope,
                        js.get(&js.get(&result, "error")?, "message")?,
                        js.string("approver"),
                    )
                    .await;
            }
        }
        Ok(final_result)
    }
}

fn next_policy<J: Js>(js: J, iter: &J::Value, next: &J::Value) -> JsResult<J, Option<J::Value>> {
    let item = js.invoke(next, iter, &[])?;
    if js.truthy(&js.get(&item, "done")?) {
        Ok(None)
    } else {
        js.get(&item, "value").map(Some)
    }
}

fn resolved_verdict<J: Js>(js: J, kind: &str, reason: Option<J::Value>) -> JsResult<J> {
    let verdict = js.record(&[("kind", js.string(kind))])?;
    if let Some(reason) = reason {
        js.define(&verdict, "reason", &reason)?;
    }
    js.call(&js.global_value("Promise")?, "resolve", &[verdict])
}

fn before<J: Js>(js: J, bound: &J::Value, review: bool) -> JsResult<J> {
    let policy = js.get(bound, "policy")?;
    let state = js.get(bound, "state")?;
    let hook = js.get(&policy, "before")?;
    let rewrite = !review && js.truthy(&js.opt_call(&policy, "rewritesArguments", &[js.get(&state, "context")?])?);
    let context = js.get(&state, "context")?;
    let context = if rewrite {
        let replace = bind_callback(js, &state, move |[state, args, _]| replace_args(js, &state, args))?;
        overlay(js, context, &[("replaceArgs", replace)])?
    } else {
        context
    };
    let next = bind_callback(js, bound, move |[bound, _, _]| {
        let state = js.get(&bound, "state")?;
        let invalid = js.get(&state, "invalid")?;
        if js.is_undefined(&invalid) {
            js.invoke(&js.get(&bound, "next")?, &js.undefined(), &[])
        } else {
            resolved_verdict(js, "deny", Some(invalid))
        }
    })?;
    js.invoke(&hook, &policy, &[context, next])
}

fn replace_args<J: Js>(js: J, state: &J::Value, args: J::Value) -> JsResult<J> {
    let replaced = (|| {
        let context = js.get(state, "context")?;
        let tool = js.get(&context, "tool")?;
        let extended = overlay(js, js.get(state, "context")?, &[])?;
        let args = if js.is_undefined(&js.opt_get(&tool, "parse")?) {
            args
        } else {
            js.call(&tool, "parse", &[args])?
        };
        js.set(&extended, "args", &args)?;
        js.set(state, "context", &extended)
    })();
    if let Err(error) = replaced {
        js.caught(error)?;
        js.set(
            state,
            "invalid",
            &js.string("a policy supplied invalid replacement arguments"),
        )?;
    }
    Ok(js.undefined())
}

fn classify<J: Js>(js: J, answer: J::Value) -> ApprovalPolicy {
    approval_policy(&js.text(&answer).unwrap_or_default())
}
