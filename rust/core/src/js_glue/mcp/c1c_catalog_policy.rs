use crate::js_glue::{Js, JsResult, callback::bind_callback, iterable};

pub(super) fn select<J: Js>(js: J, tools: &J::Value, filter: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let runtime = js.call(hooks, "requireMcpRuntime", &[])?;
    let plan = js.get_static(&runtime, "mcpCatalogPlan")?;
    let allow = js.opt_get_static(filter, "allow")?;
    let deny = js.opt_get_static(filter, "deny")?;
    let deny = if js.nullish(&deny) { js.array(&[])? } else { deny };
    let words = catalog_words(js, tools, &allow, &deny)?;
    let indices = js.invoke(&plan, &js.undefined(), &[words])?;
    let lookup = bind_callback(js, tools, move |[tools, index, _]| {
        js.call_static(&js.global_value("Reflect")?, "get", &[tools, index])
    })?;
    js.call_static(&js.global_value("Array")?, "from", &[indices, lookup])
}

fn catalog_words<J: Js>(js: J, tools: &J::Value, allow: &J::Value, deny: &J::Value) -> JsResult<J> {
    let allow_length = js.opt_get_static(allow, "length")?;
    let allow_count = js.numeric(&allow_length).unwrap_or_default();
    let deny_count = length(js, deny)?;
    let total = 2.0 + allow_count + deny_count + length(js, tools)?;
    let words = js.new_instance("Uint32Array", &[js.number(total)])?;
    let allow_header = if js.nullish(&allow_length) {
        js.number(f64::from(u32::MAX))
    } else {
        allow_length
    };
    js.set_static(&words, "0", &allow_header)?;
    js.set_static(&words, "1", &js.get_static(deny, "length")?)?;

    let names = js.new_instance("Map", &[])?;
    let mut offset = 2_u64;
    let mut append = |name| {
        let token = intern(js, &names, name)?;
        js.set(&words, &offset.to_string(), &token)?;
        offset += 1;
        Ok(())
    };
    if !js.is_undefined(allow) {
        iterable::for_each(js, allow, &mut append)?;
    }
    iterable::for_each(js, deny, &mut append)?;
    iterable::for_each(js, tools, |tool| append(js.get_static(&tool, "name")?))?;
    Ok(words)
}

fn length<J: Js>(js: J, value: &J::Value) -> JsResult<J, f64> {
    Ok(js.numeric(&js.get_static(value, "length")?).unwrap_or(f64::NAN))
}

fn intern<J: Js>(js: J, names: &J::Value, name: J::Value) -> JsResult<J> {
    let token = js.call_static(names, "get", std::slice::from_ref(&name))?;
    if !js.is_undefined(&token) {
        return Ok(token);
    }
    let size = js.numeric(&js.get_static(names, "size")?).unwrap_or_default();
    let token = js.number(size + 1.0);
    js.call_static(names, "set", &[name, token.clone()])?;
    Ok(token)
}
