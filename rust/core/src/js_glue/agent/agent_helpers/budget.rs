//! Bounded skill diagnostics, compaction and token budgets, middle truncation, and the history
//! prefix a forked worker may start from.

use super::super::super::{Js, JsResult, Type};
use super::{arithmetic, hook, number_of, undefined_or};
use crate::memory::{CompactionBudgetInput, resolve_compaction_budget};
use crate::{js_glue::sync_policy, js_json_utf16, skill::provider::validate};

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    let first = at("1")?;
    match action {
        "diagnostic" => diagnostic(js, hooks, [first, at("2")?, at("3")?, at("4")?]),
        "candidateId" => candidate_identifier(js, hooks, &first),
        "boundedId" => bounded_identifier(js, hooks, &first),
        "modelBudget" => model_budget(js, hooks, &first, &at("2")?),
        "resolveBudget" => resolve_budget(js, hooks, (&first, &at("2")?), at("3")?),
        "estimate" => estimate(js, hooks, &first),
        "estimateBlocks" => {
            let total = crate::run_engine::estimate::text_blocks(
                js.elements(&first)?,
                |block| Ok::<_, J::Error>(js.text(&js.get(block, "type")?).unwrap_or_default()),
                |block| {
                    Ok(js
                        .numeric(&estimate(js, hooks, &js.get(block, "text")?)?)
                        .unwrap_or(f64::NAN))
                },
            )?;
            Ok(js.number(total))
        }
        "truncate" => truncate(js, hooks, first, at("2")?),
        "preview" => js.get(&truncate(js, hooks, first, at("2")?)?, "text"),
        "historyPrefix" => history_prefix(js, &first),
        _ => Err(js.error("TypeError", "Unknown agent budget command")),
    }
}

/// Reports one rejected skill candidate; observer failures never disable discovery.
fn diagnostic<J: Js>(js: J, hooks: &J::Value, [observer, provider, candidate, reason]: [J::Value; 4]) -> JsResult<J> {
    if js.is_undefined(&observer) {
        return Ok(js.undefined());
    }
    let provider = bounded_identifier(js, hooks, &provider)?;
    let provider = validate::diagnostic_provider((!js.is_undefined(&provider)).then_some(provider), |fallback| {
        js.string(fallback)
    });
    let candidate = candidate_identifier(js, hooks, &candidate)?;
    let mut fields = vec![
        ("type", js.string(validate::EVENT)),
        ("code", js.get(hooks, "SKILL_CANDIDATE_DIAGNOSTIC_CODE")?),
        ("providerId", provider),
    ];
    if !js.is_undefined(&candidate) {
        fields.push(("candidateId", candidate));
    }
    fields.push(("reason", reason));
    let diagnostic = js.call(&js.global_value("Object")?, "freeze", &[js.record(&fields)?])?;
    if let Err(error) = js.invoke(&observer, &js.undefined(), &[diagnostic]) {
        js.caught(error)?;
    }
    Ok(js.undefined())
}

/// The candidate's own data `id`, bounded; accessors and unreadable objects have none.
fn candidate_identifier<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J> {
    if js.type_of(value) != Type::Object {
        return Ok(js.undefined());
    }
    let id = (|| {
        let object = js.global_value("Object")?;
        let descriptor = js.call(&object, "getOwnPropertyDescriptor", &[value.clone(), js.string("id")])?;
        if !js.is_undefined(&descriptor) && js.has(&descriptor, "value")? {
            return js.get(&descriptor, "value");
        }
        Ok(js.undefined())
    })();
    match id {
        Ok(id) => bounded_identifier(js, hooks, &id),
        Err(error) => {
            js.caught(error)?;
            Ok(js.undefined())
        }
    }
}

/// Text without control characters, cut to the diagnostic limit; empty text is no identifier.
fn bounded_identifier<J: Js>(js: J, _hooks: &J::Value, value: &J::Value) -> JsResult<J> {
    if js.type_of(value) != Type::String {
        return Ok(js.undefined());
    }
    let text = sync_policy::encode(js, value.clone())?;
    let units = js_json_utf16::units(text.as_str().unwrap_or_default());
    let bounded = validate::identifier(units.into_iter());
    if bounded.is_empty() {
        return Ok(js.undefined());
    }
    sync_policy::decode(js, serde_json::Value::String(js_json_utf16::from_units(bounded)))
}

/// The model's context window and output reserve, with call configuration taking precedence.
fn model_budget<J: Js>(js: J, hooks: &J::Value, config: &J::Value, info: &J::Value) -> JsResult<J> {
    let configured = js.get(config, "contextWindow")?;
    let window = crate::model_limits::selected_window((!js.nullish(&configured)).then_some(configured), || {
        let found = js.opt_get(&js.get(info, "context")?, "contextWindow")?;
        Ok::<_, J::Error>((!js.is_undefined(&found)).then_some(found))
    })?;
    let Some(window) = window else { return Ok(js.null()) };
    let requested = js.get(config, "maxTokens")?;
    let reserve = crate::model_limits::output_reserve(
        (!js.nullish(&requested)).then_some(requested),
        || {
            let value = hook(
                js,
                hooks,
                "defaultOutputTokens",
                &[info.clone(), js.object()?, window.clone()],
            )?;
            Ok::<_, J::Error>((!js.nullish(&value)).then_some(value))
        },
        || {
            let output = undefined_or(js, js.get(info, "maxOutputTokens")?, js.number(0.0));
            Ok((arithmetic(js, &window)?, number_of(js, &output)?))
        },
        |value| js.number(value),
    )?;
    js.record(&[("contextWindow", window), ("outputReserve", reserve)])
}

/// Threshold and retained tokens from the policy and model budget, or `null` when unbounded.
fn resolve_budget<J: Js>(
    js: J,
    hooks: &J::Value,
    (policy, budget): (&J::Value, &J::Value),
    total: J::Value,
) -> JsResult<J> {
    hook(js, hooks, "requireRustRuntime", &[])?;
    let window = js.opt_get(budget, "contextWindow")?;
    let windowless = js.is_undefined(&window);
    let reserve = if windowless {
        js.number(0.0)
    } else {
        undefined_or(js, js.opt_get(budget, "outputReserve")?, js.number(0.0))
    };
    let context_ratio = if windowless {
        js.undefined()
    } else {
        js.get(policy, "thresholdRatio")?
    };
    let max_input = js.get(policy, "maxInputTokens")?;
    if !CompactionBudgetInput::bounded(!windowless, !js.is_undefined(&max_input)) {
        return Ok(js.null());
    }
    let threshold_ratio = if windowless {
        js.get(policy, "thresholdRatio")?
    } else {
        context_ratio
    };
    let retain = js.get(policy, "retainTokens")?;
    let retain_ratio = if js.nullish(&retain) {
        undefined_or(
            js,
            js.get(policy, "retainRatio")?,
            js.number(crate::compaction_config::RETAIN_RATIO),
        )
    } else {
        js.number(0.0)
    };
    let maximum = !js.is_undefined(&max_input);
    let fixed = !js.is_undefined(&retain);
    // Float64Array applies the caller's numeric coercions in their original order.
    let values = [
        undefined_or(js, window, js.number(0.0)),
        reserve,
        undefined_or(js, max_input, js.number(0.0)),
        threshold_ratio,
        undefined_or(js, retain, js.number(0.0)),
        retain_ratio,
        total,
    ];
    let values = js.call(&js.global_value("Float64Array")?, "of", &values)?;
    projected_budget(js, &values, (!windowless, maximum, fixed))
}

fn projected_budget<J: Js>(js: J, values: &J::Value, (has_window, maximum, fixed): (bool, bool, bool)) -> JsResult<J> {
    let number = |key| Ok::<_, J::Error>(js.numeric(&js.get_static(values, key)?).unwrap_or(f64::NAN));
    let input = CompactionBudgetInput {
        context: has_window.then_some((number("0")?, number("1")?)),
        max_input_tokens: maximum.then_some(number("2")?),
        threshold_ratio: number("3")?,
        retain_tokens: fixed.then_some(number("4")?),
        retain_ratio: number("5")?,
        total_tokens: number("6")?,
    };
    let Some([threshold, retained]) = resolve_compaction_budget(input) else {
        return Ok(js.null());
    };
    js.record(&[
        ("thresholdTokens", js.number(threshold)),
        ("retainTokens", js.number(retained)),
    ])
}

/// Four UTF-16 units per token, estimated by the tool runtime.
fn estimate<J: Js>(js: J, hooks: &J::Value, text: &J::Value) -> JsResult<J> {
    let runtime = hook(js, hooks, "requireToolRuntime", &[])?;
    let units = js.get(text, "length")?;
    js.call(&runtime, "toolEstimateTokens", &[units])
}

/// The text with its middle replaced by an omission marker, fitting `maxTokens`.
fn truncate<J: Js>(js: J, hooks: &J::Value, text: J::Value, max_tokens: J::Value) -> JsResult<J> {
    let original = estimate(js, hooks, &text)?;
    let tokens = js.numeric(&original).unwrap_or(f64::NAN);
    if crate::tool_output::fits(tokens, number_of(js, &max_tokens)?) {
        return js.record(&[("text", text), ("originalTokens", original)]);
    }
    let runtime = hook(js, hooks, "requireToolRuntime", &[])?;
    let limit = arithmetic(js, &max_tokens)?;
    let budget = js.number(limit);
    let mut window = js.opt_call(&runtime, "toolTextWindowText", &[text.clone(), budget.clone()])?;
    if js.nullish(&window) {
        let units = hook(js, hooks, "utf16Units", std::slice::from_ref(&text))?;
        window = js.call(&runtime, "toolTextWindow", &[units, budget])?;
    }
    let (head, tail) = (js.get(&window, "0")?, js.get(&window, "1")?);
    if js.is_undefined(&head) || js.is_undefined(&tail) {
        return Err(js.error("Error", "invalid tool output truncation window"));
    }
    let omitted = js.global_call("String", &[js.number(tokens - limit)])?;
    let marker = hook(js, hooks, "toolPolicy", &[js.string("omissionMarker"), omitted])?;
    let start = js.call(&text, "slice", &[js.number(0.0), head])?;
    let end = js.call(&text, "slice", &[tail])?;
    let shortened = js.call(&start, "concat", &[marker, end])?;
    js.record(&[("text", shortened), ("originalTokens", original)])
}

type Key = (bool, String);
type Progress = crate::history::prefix::Prefix<Key>;

// Valid IDs are strings. Preserve SameValueZero for untyped caller data too.
fn identity<J: Js>(js: J, other: &mut Option<J::Value>, value: J::Value) -> JsResult<J, Key> {
    if let Some(text) = js.text(&value) {
        return Ok((true, text));
    }
    if other.is_none() {
        *other = Some(js.new_instance("Map", &[])?);
    }
    let map = other
        .as_ref()
        .ok_or_else(|| js.error("Error", "missing identity map"))?;
    if let Some(id) = js.text(&js.call(map, "get", std::slice::from_ref(&value))?) {
        return Ok((false, id));
    }
    let id = js.numeric(&js.get(map, "size")?).unwrap_or_default().to_string();
    js.call(map, "set", &[value, js.string(&id)])?;
    Ok((false, id))
}

fn assistant_calls<J: Js>(
    js: J,
    event: &J::Value,
    progress: &mut Progress,
    other: &mut Option<J::Value>,
) -> JsResult<J, ()> {
    for block in js.elements(&js.get(&js.get(event, "message")?, "content")?)? {
        if js.equal(&js.get(&block, "type")?, &js.string("tool-call")) {
            progress.called(identity(js, other, js.get(&block, "id")?)?);
        }
    }
    Ok(())
}

fn history_prefix<J: Js>(js: J, snapshot: &J::Value) -> JsResult<J> {
    let mut progress = Progress::default();
    let mut other = None;
    for (entry, position) in js.elements(&js.get(snapshot, "entries")?)?.into_iter().zip(1_u32..) {
        let event = js.get(&entry, "event")?;
        let kind = js.text(&js.get(&event, "kind")?).unwrap_or_default();
        match kind.as_str() {
            "tool-call" => progress.called(identity(js, &mut other, js.get(&event, "callId")?)?),
            "tool-result" => progress.resolved(&identity(js, &mut other, js.get(&event, "callId")?)?),
            "assistant" => assistant_calls(js, &event, &mut progress, &mut other)?,
            _ => {}
        }
        let interrupted = kind == "assistant" && js.equal(&js.get(&event, "interrupted")?, &js.boolean(true));
        progress.finish_row(position, interrupted);
    }
    js.call(
        &js.get(snapshot, "entries")?,
        "slice",
        &[js.number(0.0), js.number(f64::from(progress.through()))],
    )
}
