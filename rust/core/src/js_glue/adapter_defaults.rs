use super::{Js, JsResult, callback, leaf_effect as effect, promise};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let mode = js.text(&js.get(args, "0")?).unwrap_or_default();
    let adapter = js.get(args, "1")?;
    let provider = js.get(args, "2")?;
    match mode.as_str() {
        "provider" => js.record(&[("id", provider.clone()), ("name", provider)]),
        "list" => resolve(js, js.array(&[])?),
        "model" => {
            let model = js.get(args, "3")?;
            resolve(
                js,
                js.record(&[("provider", provider), ("id", model.clone()), ("name", model)])?,
            )
        }
        "catalog" => {
            let options = js.get(args, "3")?;
            promise::promise(js, |scope| async move {
                catalog(js, &scope, &adapter, (provider, &options)).await
            })
        }
        _ => Err(js.error("TypeError", "Unknown adapter default operation")),
    }
}

fn resolve<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call_static(&js.global_value("Promise")?, "resolve", &[value])
}

async fn catalog<J: Js>(
    js: J,
    scope: &promise::Scope<J>,
    adapter: &J::Value,
    (provider, options): (J::Value, &J::Value),
) -> JsResult<J> {
    let models = callback::call_value(js, scope, "listModels", || {
        js.call_static(
            adapter,
            "listModels",
            &[provider.clone(), js.get_static(options, "signal")?],
        )
    })
    .await?;
    let date = js.new_instance("Date", &[])?;
    let timestamp = js.call_static(&date, "toISOString", &[])?;
    let info = js.object()?;
    js.spread(&info, js.call_static(adapter, "providerInfo", &[provider])?)?;
    let info = effect::freeze(js, info)?;
    use crate::composition::registry::catalog::{UNCACHED, generation_state};
    let empty = js.numeric(&js.get_static(&models, "length")?) == Some(0.0);
    let state = generation_state(empty).name();
    let items = js.call_static(&js.global_value("Array")?, "from", &[models])?;
    let items = effect::freeze(js, items)?;
    effect::freeze(
        js,
        js.record(&[
            ("provider", info),
            ("state", js.string(state)),
            ("revision", js.string(UNCACHED)),
            ("models", items),
            ("observedAt", timestamp),
        ])?,
    )
}
