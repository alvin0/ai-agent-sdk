use super::freeze;
use crate::js_glue::{Js, JsResult, callback::callback_with, iterable, promise::promise};
use crate::provider_openai::dual::{self, Dispatch, OpenAiApi, Publication};

pub(in crate::js_glue::provider) fn bind<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    callback_with(js, state, dispatch)
}

fn dispatch<J: Js>(js: J, state: J::Value, args: &[J::Value]) -> JsResult<J> {
    let Some((method, args)) = args.split_first() else {
        return Err(js.error("TypeError", "Missing OpenAI adapter operation"));
    };
    let method = js.text(method).unwrap_or_default();
    let responses = js.get(&state, "0")?;
    let chat = js.get(&state, "1")?;
    let side = |api| match api {
        OpenAiApi::Responses => &responses,
        OpenAiApi::ChatCompletions => &chat,
    };
    match dual::dispatch(&method) {
        Dispatch::Provider => js.call(side(OpenAiApi::Responses), &method, args),
        Dispatch::Both { snapshot } => {
            let args = args.to_vec();
            let [first, second] = OpenAiApi::order().map(|api| side(api).clone());
            promise(js, move |scope| async move {
                let first = js.call(&first, &method, &args)?;
                let second = js.call(&second, &method, &args)?;
                let results = scope
                    .wait_result(js.call(&js.global_value("Promise")?, "all", &[js.array(&[first, second])?]))
                    .await?;
                let first = js.get(&results, "0")?;
                let second = js.get(&results, "1")?;
                if !snapshot {
                    let first = iterable::collect(js, &first)?;
                    let second = iterable::collect(js, &second)?;
                    return combine(js, first, second);
                }
                catalog(js, &first, &second)
            })
        }
        Dispatch::Model { stream } => {
            let model = if stream {
                js.get(&args.first().cloned().unwrap_or_else(|| js.undefined()), "model")?
            } else {
                args.get(1).cloned().unwrap_or_else(|| js.undefined())
            };
            let api = js.call(&js.get(&state, "2")?, "get", &[model])?;
            let selected = js.text(&api).map(|name| OpenAiApi::select(&name));
            let fallback = OpenAiApi::select(&js.text(&js.get(&state, "3")?).unwrap_or_default());
            js.call(side(fallback.resolve(selected)), &method, args)
        }
    }
}

fn catalog<J: Js>(js: J, first: &J::Value, second: &J::Value) -> JsResult<J> {
    let first_models = iterable::collect(js, &js.get(first, "models")?)?;
    let second_models = iterable::collect(js, &js.get(second, "models")?)?;
    let models = combine(js, first_models, second_models)?;
    let provider = js.get(first, "provider")?;
    let empty = js.numeric(&js.get(&models, "length")?) == Some(0.);
    let revision = |catalog| {
        js.get(catalog, "revision")
            .map(|value| js.text(&value).unwrap_or_default())
    };
    let publication = Publication::new(empty, &revision(first)?, &revision(second)?);
    freeze(
        js,
        js.record(&[
            ("provider", provider),
            ("state", js.string(publication.state.name())),
            ("revision", js.string(&publication.revision)),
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
