//! Ordered live reads for getters, proxies and metadata with host references.
use crate::js_glue::{Js, JsResult, callback::bind_callback};
use crate::model_limits::window::{catalog_output, catalog_window};

fn number<J: Js>(js: J, value: &J::Value) -> f64 {
    if js.is_undefined(value) {
        f64::NAN
    } else {
        js.numeric(value).filter(|v| !v.is_nan()).unwrap_or(f64::INFINITY)
    }
}

fn route<J: Js>(js: J, item: &J::Value, window: J::Value) -> JsResult<J, [f64; 12]> {
    let mut row = [f64::NAN; 12];
    row[1] = number(js, &window);
    if js.is_undefined(item) || js.is_undefined(&window) {
        return Ok(row);
    }
    let read = |key| js.get_static(item, key);
    if js.is_undefined(&read("maxContextWindow")?) {
        if !js.is_undefined(&read("contextWindow")?) || !js.is_undefined(&read("defaultContextWindow")?) {
            row[3] = 1.;
        }
        row[4] = js.numeric(&read("maxTokens")?).unwrap_or_default();
    } else {
        row[2] = number(js, &read("maxContextWindow")?);
    }
    row[5] = js.numeric(&read("defaultMaxTokens")?).unwrap_or_default();
    Ok(row)
}

fn details<J: Js>(js: J, item: &J::Value, provider: J::Value, id: J::Value) -> JsResult<J> {
    if js.is_undefined(item) {
        return js.record_static(&[("provider", provider), ("id", id.clone()), ("name", id)]);
    }
    let read = |key| js.get_static(item, key);
    let id = read("id")?;
    let name = read("name")?;
    let name = if js.nullish(&name) { read("id")? } else { name };
    let info = js.record_static(&[("provider", provider), ("id", id), ("name", name)])?;
    for key in [
        "description",
        "inputModalities",
        "outputModalities",
        "nativeTools",
        "maxTokens",
        "reasoning",
        "outputModalities",
    ] {
        if !js.is_undefined(&read(key)?) {
            let target = if key == "maxTokens" { "maxOutputTokens" } else { key };
            js.set_static(&info, target, &read(key)?)?;
        }
    }
    Ok(info)
}

fn context<J: Js>(js: J, info: &J::Value, item: &J::Value, row: &mut [f64; 12]) -> JsResult<J, (f64, bool)> {
    for (slot, key) in row[6..10].iter_mut().zip([
        "defaultContextWindow",
        "maxContextWindow",
        "standardPriceInputTokens",
        "contextWindow",
    ]) {
        let v = js.opt_get_static(item, key)?;
        if key == "maxContextWindow" || !js.nullish(&v) {
            *slot = number(js, &v);
        }
    }
    let plan = catalog_window(row);
    if let Some((kind, message)) = crate::model_limits::window::window_error(plan) {
        return Err(js.error(kind, message));
    }
    let read = |shift: u32| {
        usize::try_from((plan >> shift) & 15)
            .ok()
            .and_then(|k| row.get(k))
            .copied()
            .unwrap_or(f64::NAN)
    };
    let window = read(4);
    if !window.is_nan() {
        let ctx = js.record_static(&[("contextWindow", js.number(window))])?;
        for (key, n) in [
            ("defaultContextWindow", read(8)),
            ("maxContextWindow", row[7]),
            ("standardPriceInputTokens", row[8]),
        ] {
            if !n.is_nan() {
                js.set_static(&ctx, key, &js.number(n))?;
            }
        }
        if plan & 8192 != 0 {
            js.set_static(&ctx, "pricingWarning", &js.string("extended-context-may-cost-more"))?;
        }
        js.set_static(info, "context", &ctx)?;
    }
    Ok((window, plan & 4096 != 0))
}

pub(super) fn resolve<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let get = |key| js.get_static(args, key);
    let id = get("1")?;
    let find = bind_callback(js, &id, move |[id, item, _]| {
        Ok(js.boolean(js.equal(&js.get_static(&item, "id")?, &id)))
    })?;
    let item = js.call_static(&get("2")?, "find", &[find])?;
    let defaults = get("3")?;
    let mut row = route(js, &item, js.get_static(&defaults, "1")?)?;
    let info = details(js, &item, get("0")?, id)?;
    let (window, dropped) = context(js, &info, &item, &mut row)?;
    let own = js.opt_get_static(&item, "defaultMaxTokens")?;
    let output = if js.nullish(&own) {
        let ceiling = js.opt_get_static(&item, "maxTokens")?;
        let fallback = js.get_static(&defaults, "0")?;
        let limit = if dropped {
            number(js, &js.opt_get_static(&item, "maxTokens")?)
        } else {
            window
        };
        match catalog_output(number(js, &ceiling), number(js, &fallback), limit, false) {
            1 => ceiling,
            2 => fallback,
            _ => js.undefined(),
        }
    } else {
        own
    };
    if !js.is_undefined(&output) {
        js.set_static(&info, "defaultMaxTokens", &output)?;
    }
    Ok(info)
}
