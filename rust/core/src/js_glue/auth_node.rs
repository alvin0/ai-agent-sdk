//! `nodeGlue('authNode', [action, inputs], hooks)`: auth-node's browser logins and the CLI
//! effect tables for the Codex, Antigravity and Copilot commands. Provider packages, the
//! credential stores and the loopback listener arrive through `hooks`.

mod antigravity_cli;
mod browser;
mod codex_cli;
mod copilot_cli;
mod usage;

use super::{Js, JsResult, callback::callback_with};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let inputs = js.get(args, "1")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "codexBrowserLogin" => browser::codex(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "antigravityBrowserLogin" => browser::antigravity(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "reportUsage" => usage::report(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "cliEffects" => {
            let provider = js.text(&at("0")?).unwrap_or_default();
            let state = js.record(&[("hooks", hooks), ("flags", at("1")?), ("signal", at("2")?)])?;
            match provider.as_str() {
                "codex" => effects(js, &state, &codex_cli::NAMES, codex_cli::effect),
                "antigravity" => effects(js, &state, &antigravity_cli::NAMES, antigravity_cli::effect),
                _ => effects(js, &state, &copilot_cli::NAMES, copilot_cli::effect),
            }
        }
        _ => Err(js.error("TypeError", "Unknown auth-node operation")),
    }
}

type Effect<J> = fn(J, &<J as Js>::Value, &str, <J as Js>::Value) -> JsResult<J>;

/// The `[name, effect]` table a CLI command runs; every effect shares one state record.
fn effects<J: Js>(js: J, state: &J::Value, names: &[&'static str], effect: Effect<J>) -> JsResult<J> {
    let mut pairs = Vec::with_capacity(names.len());
    for &name in names {
        let callback = callback_with(js, state, move |js, state, args| {
            effect(js, &state, name, arg(js, args, 0))
        })?;
        pairs.push(js.array(&[js.string(name), callback])?);
    }
    js.array(&pairs)
}

fn hook<J: Js>(js: J, state: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(&js.get(state, "hooks")?, name)?, &js.undefined(), args)
}

fn arg<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

/// `flags[name] === undefined ? {} : { [key]: flags[name] }` spread into `target`.
fn optional_flag<J: Js>(js: J, state: &J::Value, target: &J::Value, (name, key): (&str, &str)) -> JsResult<J, ()> {
    let value = js.get(&js.get(state, "flags")?, name)?;
    if !js.is_undefined(&value) {
        js.set(target, key, &value)?;
    }
    Ok(())
}
