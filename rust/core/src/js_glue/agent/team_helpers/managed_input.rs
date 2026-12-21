//! Merge tool inputs and parse team capability arguments.
use super::super::super::{Js, JsResult, callback::callback_with};
use super::hook;

pub(super) fn input<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    match action {
        "merge" => {
            let registry = js.construct(&js.get(hooks, "ToolRegistry")?, &[])?;
            let supplied = hook(js, hooks, "toolDefinitions", &[at("1")?])?;
            for tool in js.elements(&supplied)?.into_iter().chain(js.elements(&at("2")?)?) {
                js.call(&registry, "register", &[tool])?;
            }
            Ok(registry)
        }
        "parse" => parse(js, hooks, (&js.text(&at("1")?).unwrap_or_default(), at("2")?)),
        _ => Err(js.error("TypeError", "Unknown managed tool input command")),
    }
}

/// `policy('args.' + kind, isPlainRecord, effect)`: Rust reads the keys and values it needs.
pub(super) fn parse<J: Js>(js: J, hooks: &J::Value, (kind, raw): (&str, J::Value)) -> JsResult<J> {
    let record = js.type_of(&raw) == super::super::super::Type::Object && !js.is_array(&raw)?;
    let effect = callback_with(js, &raw, |js, raw, args| {
        let arg = |index: usize| args.get(index).cloned().unwrap_or_else(|| js.undefined());
        if js.equal(&arg(0), &js.string("keys")) {
            return js.call(&js.global_value("Object")?, "keys", &[raw]);
        }
        let value = js.get(&raw, &js.text(&arg(1)).unwrap_or_default())?;
        js.record(&[("defined", js.boolean(!js.is_undefined(&value))), ("value", value)])
    })?;
    let operation = js.string(&format!("args.{kind}"));
    hook(js, hooks, "policy", &[operation, js.boolean(record), effect])
}
