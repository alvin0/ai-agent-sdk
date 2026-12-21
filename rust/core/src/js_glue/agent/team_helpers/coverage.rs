//! Managed batch coverage: Rust tracks each item's status; the instance keeps one waiter per item
//! that resolves when Rust reports the item usable or finished.

use super::super::super::{Js, JsResult, promise::promise};
use super::hook;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let this = js.get(args, "1")?;
    let at = |index: &str| js.get(args, index);
    let rust = |operation: &str, input: Option<J::Value>| {
        let mut args = vec![js.string(operation)];
        args.extend(input);
        js.call(&this, "rust", &args)
    };
    match action {
        "init" => {
            js.set(&this, "rust", &hook(js, hooks, "teamSurface", &[])?)?;
            js.set(&this, "waiters", &js.construct(&js.global_value("Map")?, &[])?)
                .map(|()| js.undefined())
        }
        "assign" => {
            let names = at("2")?;
            rust(
                "coverage.assign",
                Some(js.record(&[("names", names.clone()), ("ids", at("3")?)])?),
            )?;
            let waiters = js.get(&this, "waiters")?;
            for name in js.elements(&names)? {
                js.call(&waiters, "set", &[name, hook(js, hooks, "deferred", &[])?])?;
            }
            Ok(js.undefined())
        }
        "update" => {
            let target = at("2")?;
            let usable = at("4")?;
            let usable = js.boolean(!js.is_undefined(&usable) && js.truthy(&usable));
            let input = js.record(&[("target", target.clone()), ("status", at("3")?), ("usable", usable)])?;
            if js.truthy(&rust("coverage.update", Some(input))?) {
                js.call(&waiter(js, &this, target)?, "resolve", &[])?;
            }
            Ok(js.undefined())
        }
        "wait" => js.get(&waiter(js, &this, at("2")?)?, "promise"),
        "settled" => settled(js, &this),
        "view" => rust("coverage.view", None),
        _ => Err(js.error("TypeError", "Unknown batch coverage command")),
    }
}

fn waiter<J: Js>(js: J, this: &J::Value, target: J::Value) -> JsResult<J> {
    js.call(&js.get(this, "waiters")?, "get", &[target])
}

/// Resolves once every assigned item's waiter has resolved.
fn settled<J: Js>(js: J, this: &J::Value) -> JsResult<J> {
    let this = this.clone();
    promise(js, move |scope| async move {
        let values = js.call(&js.get(&this, "waiters")?, "values", &[])?;
        let mut promises = Vec::new();
        for waiter in js.elements(&js.call(&js.global_value("Array")?, "from", &[values])?)? {
            promises.push(js.get(&waiter, "promise")?);
        }
        let all = js.call(&js.global_value("Promise")?, "all", &[js.array(&promises)?]);
        scope.wait_result(all).await?;
        Ok(js.undefined())
    })
}
