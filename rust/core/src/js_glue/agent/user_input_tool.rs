use super::{Js, JsResult};
use crate::{
    js_glue::{
        callback::bind_callback,
        promise::{Deferred, Scope, promise},
    },
    mode::user_input::{InputSettlement, input_settlement, timeout_message},
};

pub(super) fn create<J: Js>(js: J, options: &J::Value, hooks: J::Value) -> JsResult<J> {
    let mode = js.get(options, "mode")?;
    let state = js.record(&[("options", options.clone()), ("hooks", hooks.clone())])?;
    let execute = bind_callback(js, &state, move |[state, input, context]| {
        promise(js, |scope| async move {
            let tool = InputTool::new(js, &state, context, js.get(&input, "questions")?)?;
            tool.run(&scope).await
        })
    })?;
    let description = if js.equal(&mode, &js.string("deep-human-in-loop")) {
        "Ask the user one to three short questions when a material choice or missing fact requires human input, \
         then wait for the response. Provide 2-3 mutually exclusive suggestions; \
         free-form input is added by the client."
    } else {
        "Ask the user one to three short clarification questions only when blocked, then wait for the response. \
         Provide suggested choices; free-form input is added by the client."
    };
    let definition = js.record(&[
        ("name", js.get(&hooks, "name")?),
        ("budgetExempt", js.boolean(true)),
        ("awaitsPerson", js.boolean(true)),
        ("description", js.string(description)),
        ("parameters", js.call(&hooks, "requestUserInputSchema", &[])?),
        ("parse", js.get(&hooks, "parseUserInput")?),
        ("execute", execute),
    ])?;
    js.call(&hooks, "defineTool", &[definition])
}

struct InputTool<J: Js> {
    js: J,
    context: J::Value,
    questions: J::Value,
    broker: J::Value,
    deep_state: J::Value,
    emit: J::Value,
    wait_ms: J::Value,
    accounting: J::Value,
    hooks: J::Value,
}

impl<J: Js> InputTool<J> {
    fn new(js: J, state: &J::Value, context: J::Value, questions: J::Value) -> JsResult<J, Self> {
        let options = js.get(state, "options")?;
        Ok(Self {
            js,
            context,
            questions,
            broker: js.get(&options, "broker")?,
            deep_state: js.get(&options, "state")?,
            emit: js.get(&options, "emit")?,
            wait_ms: js.get(&options, "waitMs")?,
            accounting: js.get(&options, "accounting")?,
            hooks: js.get(state, "hooks")?,
        })
    }

    async fn run(&self, scope: &Scope<J>) -> JsResult<J> {
        let js = self.js;
        let operation = self.start_accounting()?;
        let request = js.record(&[
            ("requestId", js.get(&self.context, "callId")?),
            ("callId", js.get(&self.context, "callId")?),
            ("turn", js.get(&self.context, "turn")?),
            ("step", js.get(&self.context, "step")?),
            ("questions", self.questions.clone()),
            ("isBlocking", js.boolean(true)),
        ])?;
        let unanswered = if js.is_undefined(&self.wait_ms) {
            js.get(&js.new_instance("AbortController", &[])?, "signal")?
        } else {
            js.call(
                &js.global_value("AbortSignal")?,
                "timeout",
                std::slice::from_ref(&self.wait_ms),
            )?
        };
        let resume = js.call(&self.hooks, "startChildWait", std::slice::from_ref(&self.context))?;
        let result = self
            .exchange(scope, (&request, &unanswered), (&operation, &resume))
            .await;
        let result = match result {
            Ok(value) => Ok(value),
            Err(error) => match js.caught(error) {
                Ok(error) => self.failed(scope, (request, operation), error).await,
                Err(error) => Err(error),
            },
        };
        self.resume(&resume)?;
        result
    }

    async fn exchange(
        &self,
        scope: &Scope<J>,
        (request, unanswered): (&J::Value, &J::Value),
        (operation, resume): (&J::Value, &J::Value),
    ) -> JsResult<J> {
        let js = self.js;
        let signal = js.combine_abort_signals(&[self.signal()?, unanswered.clone()])?;
        let pending = js.call(&self.broker, "request", &[request.clone(), signal])?;
        js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        let event = js.record(&[("type", js.string("user-input-request")), ("request", request.clone())])?;
        scope
            .wait_result(js.invoke(&self.emit, &js.undefined(), &[event]))
            .await?;
        let response = wait_input(js, scope, &pending, (unanswered, &self.signal()?)).await?;
        self.resume(resume)?;
        self.emit_response(scope, request.clone(), response.clone()).await?;
        self.finish(response, unanswered, operation)
    }

    async fn failed(
        &self,
        scope: &Scope<J>,
        (request, operation): (J::Value, J::Value),
        error: J::Value,
    ) -> JsResult<J> {
        let js = self.js;
        if self.aborted()? {
            self.emit_response(scope, request, js.string("abort")).await?;
        }
        if !js.is_undefined(&operation) {
            let status = if self.aborted()? { "aborted" } else { "error" };
            let detail = js.record(&[("error", error.clone())])?;
            self.end_accounting(&operation, status, Some(detail))?;
        }
        Err(js.throw(error))
    }

    fn finish(&self, response: J::Value, unanswered: &J::Value, operation: &J::Value) -> JsResult<J> {
        let js = self.js;
        let abort = js.equal(&response, &js.string("abort"));
        let timeout = abort && js.truthy(&js.get(unanswered, "aborted")?) && !self.aborted()?;
        match input_settlement(abort, timeout) {
            InputSettlement::Timeout => {
                self.end_accounting(operation, "aborted", None)?;
                let message = timeout_message(js.numeric(&self.wait_ms).unwrap_or_default());
                js.record(&[("answered", js.boolean(false)), ("reason", js.string(&message))])
            }
            InputSettlement::Aborted => {
                js.set(&self.deep_state, "userAborted", &js.boolean(true))?;
                js.call(&self.context, "concludeTurn", &[])?;
                self.end_accounting(operation, "aborted", None)?;
                js.record(&[("aborted", js.boolean(true))])
            }
            InputSettlement::Answered => {
                for key in ["draftAnswer", "draftSeq", "completion"] {
                    js.set(&self.deep_state, key, &js.undefined())?;
                }
                self.end_accounting(operation, "success", None)?;
                js.call(&self.hooks, "validateUserResponse", &[response, self.questions.clone()])
            }
        }
    }

    fn start_accounting(&self) -> JsResult<J> {
        let js = self.js;
        if js.nullish(&self.accounting) {
            return Ok(js.undefined());
        }
        let data = js.record(&[("questionCount", js.get(&self.questions, "length")?)])?;
        let details = js.record(&[("toolCallId", js.get(&self.context, "callId")?), ("data", data)])?;
        js.call(&self.accounting, "startOperation", &[js.string("user-input"), details])
    }

    fn end_accounting(&self, operation: &J::Value, status: &str, detail: Option<J::Value>) -> JsResult<J, ()> {
        let js = self.js;
        if !js.is_undefined(operation) && !js.nullish(&self.accounting) {
            let mut args = vec![operation.clone(), js.string(status)];
            args.extend(detail);
            js.call(&self.accounting, "endOperation", &args)?;
        }
        Ok(())
    }

    fn resume(&self, callback: &J::Value) -> JsResult<J, ()> {
        if !self.js.nullish(callback) {
            self.js.invoke(callback, &self.js.undefined(), &[])?;
        }
        Ok(())
    }

    fn signal(&self) -> JsResult<J> {
        self.js.get(&self.context, "signal")
    }

    fn aborted(&self) -> JsResult<J, bool> {
        Ok(self.js.truthy(&self.js.get(&self.signal()?, "aborted")?))
    }

    async fn emit_response(&self, scope: &Scope<J>, request: J::Value, response: J::Value) -> JsResult<J, ()> {
        let js = self.js;
        let event = js.record(&[
            ("type", js.string("user-input-response")),
            ("request", request),
            ("response", response),
        ])?;
        scope
            .wait_result(js.invoke(&self.emit, &js.undefined(), &[event]))
            .await?;
        Ok(())
    }
}

async fn wait_input<J: Js>(
    js: J,
    scope: &Scope<J>,
    pending: &J::Value,
    (unanswered, signal): (&J::Value, &J::Value),
) -> JsResult<J> {
    if js.truthy(&js.get(unanswered, "aborted")?) || js.truthy(&js.get(signal, "aborted")?) {
        scope.checkpoint().await?;
        return Ok(js.string("abort"));
    }
    let reply = Deferred::new(js)?;
    let resolve = reply.resolve.clone();
    let abort = js.function(move |_| js.invoke(&resolve, &js.undefined(), &[js.string("abort")]))?;
    let result = async {
        js.listen(unanswered, &abort)?;
        js.listen(signal, &abort)?;
        js.call(pending, "then", &[reply.resolve, reply.reject])?;
        scope.wait_result(Ok(reply.promise)).await
    }
    .await;
    let result = result.map_err(|error| js.caught(error));
    js.unlisten(unanswered, &abort)?;
    js.unlisten(signal, &abort)?;
    match result {
        Ok(value) => Ok(value),
        Err(error) => Err(js.throw(error?)),
    }
}
