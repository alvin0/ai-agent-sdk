use super::{default, freeze};
use crate::js_glue::{Js, JsResult, callback::callback_with, iterable, promise::promise};

fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, [input, effects]: [J::Value; 2]) -> JsResult<J> {
    js.call(hooks, "policy", &[js.string(operation), input, effects])
}

pub(in crate::js_glue::provider) fn bind<J: Js>(js: J, state: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let state = js.array(&[state.clone(), hooks.clone()])?;
    callback_with(js, &state, dispatch)
}

fn dispatch<J: Js>(js: J, data: J::Value, args: &[J::Value]) -> JsResult<J> {
    let Some((method, args)) = args.split_first() else {
        return Err(js.error("TypeError", "Missing OpenAI adapter operation"));
    };
    let method = js.text(method).unwrap_or_default();
    let state = js.get(&data, "0")?;
    let hooks = js.get(&data, "1")?;
    let responses = js.get(&state, "0")?;
    let chat = js.get(&state, "1")?;
    match method.as_str() {
        "providerInfo" | "providerRetryPolicy" => js.call(&responses, &method, args),
        "listModels" | "modelCatalog" => {
            let args = args.to_vec();
            promise(js, move |scope| async move {
                let first = js.call(&responses, &method, &args)?;
                let second = js.call(&chat, &method, &args)?;
                let results = scope
                    .wait_result(js.call(&js.global_value("Promise")?, "all", &[js.array(&[first, second])?]))
                    .await?;
                let first = js.get(&results, "0")?;
                let second = js.get(&results, "1")?;
                if method == "listModels" {
                    let first = iterable::collect(js, &first)?;
                    let second = iterable::collect(js, &second)?;
                    return combine(js, first, second);
                }
                catalog(js, &first, &second)
            })
        }
        _ => {
            let model = if method == "stream" {
                js.get(&args.first().cloned().unwrap_or_else(|| js.undefined()), "model")?
            } else {
                args.get(1).cloned().unwrap_or_else(|| js.undefined())
            };
            let api = js.call(&js.get(&state, "2")?, "get", &[model])?;
            let api = default(js, api, || js.get(&state, "3"))?;
            let is_chat = policy(js, &hooks, "generationIsChat", [api, js.undefined()])?;
            js.call(if js.truthy(&is_chat) { &chat } else { &responses }, &method, args)
        }
    }
}

fn catalog<J: Js>(js: J, first: &J::Value, second: &J::Value) -> JsResult<J> {
    let first_models = iterable::collect(js, &js.get(first, "models")?)?;
    let second_models = iterable::collect(js, &js.get(second, "models")?)?;
    let models = combine(js, first_models, second_models)?;
    let provider = js.get(first, "provider")?;
    let empty = js.numeric(&js.get(&models, "length")?) == Some(0.);
    let revision = js.call(
        &js.string("dual-api:"),
        "concat",
        &[js.get(first, "revision")?, js.string("+"), js.get(second, "revision")?],
    )?;
    freeze(
        js,
        js.record(&[
            ("provider", provider),
            ("state", js.string(if empty { "empty" } else { "fresh" })),
            ("revision", revision),
            ("models", models),
            (
                "observedAt",
                js.call(&js.new_instance("Date", &[])?, "toISOString", &[])?,
            ),
        ])?,
    )
}

fn combine<J: Js>(js: J, first: J::Value, second: J::Value) -> JsResult<J> {
    freeze(js, js.call(&first, "concat", &[second])?)
}
