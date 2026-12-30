//! Bounded skill diagnostics, compaction and token budgets, middle truncation, and the history
//! prefix a forked worker may start from.

use super::super::super::{Js, JsResult, Type};
use super::{arithmetic, hook, number_of, undefined_or};

/// ASCII control characters removed from diagnostic identifiers.
const CONTROL_CHARACTERS: &str = "[\x00-\x1f\x7f]";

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
            let mut total = 0.0;
            for block in js.elements(&first)? {
                if js.equal(&js.get(&block, "type")?, &js.string("text")) {
                    total += js
                        .numeric(&estimate(js, hooks, &js.get(&block, "text")?)?)
                        .unwrap_or(f64::NAN);
                }
            }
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
    let provider = if js.is_undefined(&provider) {
        js.string("unknown")
    } else {
        provider
    };
    let candidate = candidate_identifier(js, hooks, &candidate)?;
    let mut fields = vec![
        ("type", js.string("skill-candidate-rejected")),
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
fn bounded_identifier<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J> {
    if js.type_of(value) != Type::String {
        return Ok(js.undefined());
    }
    let pattern = js.new_instance("RegExp", &[js.string(CONTROL_CHARACTERS), js.string("g")])?;
    let stripped = js.call(value, "replace", &[pattern, js.string("")])?;
    let limit = js.get(hooks, "MAX_SKILL_DIAGNOSTIC_ID_CHARS")?;
    let bounded = js.call(&stripped, "slice", &[js.number(0.0), limit])?;
    Ok(if js.string_units(&bounded).unwrap_or_default() == 0.0 {
        js.undefined()
    } else {
        bounded
    })
}

/// `Math.min` of two numbers, NaN when either is.
fn js_min(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.min(right)
    }
}

/// The model's context window and output reserve, with call configuration taking precedence.
fn model_budget<J: Js>(js: J, hooks: &J::Value, config: &J::Value, info: &J::Value) -> JsResult<J> {
    let mut window = js.get(config, "contextWindow")?;
    if js.nullish(&window) {
        window = js.opt_get(&js.get(info, "context")?, "contextWindow")?;
    }
    if js.is_undefined(&window) {
        return Ok(js.null());
    }
    let mut reserve = js.get(config, "maxTokens")?;
    if js.nullish(&reserve) {
        reserve = hook(
            js,
            hooks,
            "defaultOutputTokens",
            &[info.clone(), js.object()?, window.clone()],
        )?;
    }
    if js.nullish(&reserve) {
        let output = undefined_or(js, js.get(info, "maxOutputTokens")?, js.number(0.0));
        let half = (arithmetic(js, &window)? / 2.0).floor();
        reserve = js.number(js_min(number_of(js, &output)?, half));
    }
    js.record(&[("contextWindow", window), ("outputReserve", reserve)])
}

/// Threshold and retained tokens from the policy and model budget, or `null` when unbounded.
fn resolve_budget<J: Js>(
    js: J,
    hooks: &J::Value,
    (policy, budget): (&J::Value, &J::Value),
    total: J::Value,
) -> JsResult<J> {
    let runtime = hook(js, hooks, "requireRustRuntime", &[])?;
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
    if windowless && js.is_undefined(&max_input) {
        return Ok(js.null());
    }
    let threshold_ratio = if windowless {
        js.get(policy, "thresholdRatio")?
    } else {
        context_ratio
    };
    let retain = js.get(policy, "retainTokens")?;
    let retain_ratio = if js.nullish(&retain) {
        undefined_or(js, js.get(policy, "retainRatio")?, js.number(0.2))
    } else {
        js.number(0.0)
    };
    let presence = [&window, &max_input, &retain]
        .iter()
        .zip([1.0, 2.0, 4.0])
        .filter(|(value, _)| !js.is_undefined(value))
        .map(|(_, bit)| bit)
        .sum::<f64>();
    let zero = || js.number(0.0);
    let values = [
        undefined_or(js, window, zero()),
        reserve,
        undefined_or(js, max_input, zero()),
        threshold_ratio,
        undefined_or(js, retain, zero()),
        retain_ratio,
        total,
    ];
    let values = js.call(&js.global_value("Float64Array")?, "of", &values)?;
    let resolved = js.call(&runtime, "resolveCompactionBudget", &[js.number(presence), values])?;
    if js.numeric(&js.get(&resolved, "length")?) == Some(0.0) {
        return Ok(js.null());
    }
    js.record(&[
        ("thresholdTokens", js.get(&resolved, "0")?),
        ("retainTokens", js.get(&resolved, "1")?),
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
