use super::{Js, JsResult, Node};
use ai_agent_sdk_core::io::bridge::EffectCompletion;
use napi::{Env, bindgen_prelude::Unknown};

pub(crate) fn run_owned_task(
    env: Env,
    args: Unknown<'_>,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || ai_agent_sdk_core::js_glue::run_owned_task(js, js.root(args)?, task);
    js.return_to_js(frame, run())
}

pub(crate) fn iterate_owned_task(
    env: Env,
    args: Unknown<'_>,
    task: ai_agent_sdk_core::io::bridge::BridgeTask,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || ai_agent_sdk_core::js_glue::iterate_owned_task(js, &js.root(args)?, task);
    js.return_to_js(frame, run())
}

pub(crate) fn advance_task(
    env: Env,
    values: Unknown<'_>,
    advance: impl FnOnce(Vec<EffectCompletion>) -> napi::Result<String>,
) -> napi::Result<Unknown<'static>> {
    advance_task_with(
        env,
        |js| ai_agent_sdk_core::js_glue::decode_task_completions(js, &js.root(values)?),
        advance,
    )
}

pub(crate) fn advance_task_one(
    env: Env,
    header: f64,
    value: Unknown<'_>,
    advance: impl FnOnce(EffectCompletion, bool) -> napi::Result<String>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || {
        let (completion, direct_emit) =
            ai_agent_sdk_core::js_glue::decode_task_completion_header(js, header, &js.root(value)?)?;
        Ok(js.string(&advance(completion, direct_emit)?))
    };
    js.return_to_js(frame, run())
}

fn advance_task_with(
    env: Env,
    decode: impl FnOnce(Node) -> JsResult<Node, Vec<EffectCompletion>>,
    advance: impl FnOnce(Vec<EffectCompletion>) -> napi::Result<String>,
) -> napi::Result<Unknown<'static>> {
    let (js, frame) = Node::enter(env.raw());
    let run = || Ok(js.string(&advance(decode(js)?)?));
    js.return_to_js(frame, run())
}
