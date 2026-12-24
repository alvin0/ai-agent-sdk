//! The control that lets a program ask its user one validated question.
use super::{Js, JsResult, require_destructurable};
use crate::{
    js_glue::{callback::signature, promise::promise},
    run_engine::ProgramQuestion,
};

pub(in crate::js_glue) fn tool<J: Js>(
    js: J,
    host: &J::Value,
    [interactive, broker, timeout]: [J::Value; 3],
) -> JsResult<J> {
    if js.is_undefined(&broker) {
        return Ok(js.undefined());
    }
    let questions = js.get_static(host, "programQuestions")?;
    let state = js.record_static(&[
        ("broker", broker),
        ("timeoutMs", timeout),
        ("run", js.get_static(&questions, "runUserInputEffect")?),
    ])?;
    let execute = js.variadic(&state, execute)?;
    signature(js, &execute, "execute", 2)?;
    let tool = js.object()?;
    js.spread(&tool, js.call_static(host, "clarificationSchema", &[interactive])?)?;
    js.extend(&tool, &[("awaitsPerson", js.boolean(true)), ("execute", execute)])?;
    js.call_static(&questions, "markValidatedControl", &[tool])
}

fn execute<J: Js>(js: J, state: J::Value, input: &[J::Value]) -> JsResult<J> {
    let [args, context] = [0, 1].map(|index| input.get(index).cloned().unwrap_or_else(|| js.undefined()));
    promise(js, move |job| async move {
        let (mut question, pending, conclude) = ask(js, &state, (args, context))?;
        drop(state);
        let (conclude, receipt) = job.wait_bound(pending, conclude).await?;
        if js.text(&js.get_static(&receipt, "kind")?).as_deref() == Some("failed") {
            return Err(js.throw(js.get_static(&receipt, "cause")?));
        }
        let packet = js.text(&js.stringify(receipt)?).unwrap_or_default();
        let reply = question
            .receive(&packet)
            .map_err(|fault| js.error("Error", &fault.to_string()))?;
        settle(js, &js.parse(js.string(&reply))?, &conclude)
    })
}

/// Validate the request and forward it to the broker.
fn ask<J: Js>(
    js: J,
    state: &J::Value,
    (args, context): (J::Value, J::Value),
) -> JsResult<J, (ProgramQuestion, J::Value, J::Value)> {
    require_destructurable(js, &context, "turn", "context")?;
    let [turn, step, call, signal, conclude] =
        js.read_slots(&context, ["turn", "step", "callId", "signal", "concludeTurn"])?;
    let [broker, timeout, run] = js.read_slots(state, ["broker", "timeoutMs", "run"])?;
    let packet = js.stringify(js.record_static(&[
        ("turn", turn),
        ("step", step),
        ("callId", call),
        ("args", args),
        ("timeoutMs", timeout.clone()),
    ])?)?;
    let question =
        ProgramQuestion::new(&js.text(&packet).unwrap_or_default()).map_err(|message| js.error("Error", &message))?;
    let request = question
        .request()
        .map_err(|fault| js.error("Error", &fault.to_string()))?;
    let pending = js.invoke(
        &run,
        &js.undefined(),
        &[broker, js.parse(js.string(&request))?, timeout, signal],
    )?;
    Ok((question, pending, conclude))
}

fn settle<J: Js>(js: J, reply: &J::Value, conclude: &J::Value) -> JsResult<J> {
    match js.text(&js.get_static(reply, "kind")?).as_deref() {
        Some("failed") => {
            let message = js.get_static(reply, "message")?;
            return Err(js.throw(js.named_error("Error", message)?));
        }
        Some("conclude") if !js.nullish(conclude) => {
            js.invoke(conclude, &js.undefined(), &[])
                .or_else(|error| js.member_failure(conclude, "concludeTurn", error))?;
        }
        _ => (),
    }
    js.get_static(reply, "value")
}
