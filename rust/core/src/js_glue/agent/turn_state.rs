mod context;

use super::{Js, JsResult, overlay};
use crate::execution::policy;

pub(super) fn create<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let options = js.get(args, "0")?;
    let signal = js.get(args, "1")?;
    let emit = js.get(args, "2")?;
    let catalog = js.get(&options, "tools")?;
    let programs = if js.is_undefined(&js.get(&options, "experimentalPrograms")?) {
        js.undefined()
    } else {
        js.call(
            &hooks,
            "captureProgramGrants",
            &[js.get(&options, "experimentalPrograms")?],
        )?
    };
    let options = model_options(js, &hooks, options, &programs)?;
    let bounds = js.call(&hooks, "resolveBounds", &[js.get(&options, "bounds")?])?;
    let state = budget_state(js, &options, &bounds)?;
    let (trace_id, root) = root_trace(js, &options, &hooks)?;
    let turn = turn_number(js, &options)?;
    let started_at = js.call(&hooks, "now", &[])?;
    let clock = js.call(&hooks, "createTurnClock", &[])?;
    let sections = js.call(&hooks, "createTurnContextSections", &[options.clone(), signal.clone()])?;
    tool_state(js, &state, &hooks, (&options, &programs))?;
    js.spread(&state, clock)?;
    let values = [
        ("options", options.clone()),
        ("signal", signal.clone()),
        ("emit", emit.clone()),
        ("root", root.clone()),
        ("traceId", trace_id),
        ("turn", turn.clone()),
        ("startedAt", started_at),
        ("steps", js.number(0.0)),
        ("retriedRounds", js.number(0.0)),
        ("consecutiveFailures", js.number(0.0)),
        ("grantedRetries", js.number(0.0)),
        ("text", js.string("")),
        ("modelCallReports", js.array(&[])?),
        ("reason", js.undefined()),
        ("usageStop", js.undefined()),
        ("contextTouches", js.array(&[])?),
        ("contextSections", sections),
        (
            "appendBudgetNotice",
            js.call(&hooks, "createBudgetNoticeAppender", std::slice::from_ref(&options))?,
        ),
        ("emitMaintenance", js.call(&hooks, "maintenanceEmitter", &[emit, root])?),
        ("rootStarted", js.boolean(false)),
        ("rootEnded", js.boolean(false)),
        ("turnOperationEnded", js.boolean(false)),
        ("turnOperationId", start_operation(js, &options, turn)?),
    ];
    for (key, value) in values {
        js.set(&state, key, &value)?;
    }
    context::attach(js, &state, hooks, (programs, catalog))?;
    Ok(state)
}

fn root_trace<J: Js>(js: J, options: &J::Value, hooks: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
    let trace = js.get(options, "trace")?;
    let trace_id = js.opt_get(&trace, "traceId")?;
    let trace_id = if js.nullish(&trace_id) {
        js.call(hooks, "createTraceId", &[])?
    } else {
        trace_id
    };
    let span = js.call(hooks, "createSpanId", &[])?;
    let parent = js.opt_get(&js.get(options, "trace")?, "parentSpanId")?;
    let root = js.record(&[
        ("traceId", trace_id.clone()),
        ("spanId", span),
        ("parentSpanId", if js.nullish(&parent) { js.null() } else { parent }),
    ])?;
    Ok((trace_id, root))
}

fn budget_state<J: Js>(js: J, options: &J::Value, bounds: &J::Value) -> JsResult<J> {
    let unlimited = |key| {
        let value = js.get(bounds, key)?;
        Ok(if js.equal(&value, &js.string("auto")) {
            js.number(f64::INFINITY)
        } else {
            value
        })
    };
    let max_total = unlimited("maxTotalTokens")?;
    let max_steps = unlimited("maxSteps")?;
    let max_time = unlimited("maxTurnDurationMs")?;
    let array = js.global_value("Array")?;
    let thresholds = js.call(&array, "from", &[js.get(bounds, "toolBudgetRemindAt")?])?;
    let maximum = js.numeric(&js.get(bounds, "maxToolCalls")?).unwrap_or_default();
    let reminders = policy::budget_reminders(js.elements(&thresholds)?.iter().filter_map(|n| js.numeric(n)), maximum);
    let reminders = js.array(&reminders.into_iter().map(|value| js.number(value)).collect::<Vec<_>>())?;
    let tools = js.opt_get(&js.get(options, "finalize")?, "tools")?;
    js.record(&[
        ("bounds", bounds.clone()),
        ("maxTotalTokens", max_total),
        ("maxSteps", max_steps),
        ("maxTurnDurationMs", max_time),
        ("budgetReminders", reminders),
        ("budgetRemindersSent", js.number(0.0)),
        ("overBudgetNoticesSent", js.number(0.0)),
        ("stepReminderSent", js.boolean(false)),
        ("tokenRemindersSent", js.number(0.0)),
        ("finalizeUntil", js.undefined()),
        ("finalizeReason", js.undefined()),
        ("finalizeOrigin", js.undefined()),
        ("forcedText", js.string("")),
        ("forcedMessage", js.undefined()),
        ("finalizePromptSeq", js.undefined()),
        ("finalizeTools", js.new_instance("Set", &[tools])?),
    ])
}

fn model_options<J: Js>(js: J, hooks: &J::Value, options: J::Value, programs: &J::Value) -> JsResult<J> {
    let select = js.function(move |[pair, _, _]| {
        let grant = js.record(&[("tool", js.get(&pair, "0")?)])?;
        js.spread(&grant, js.get(&pair, "1")?)?;
        Ok(grant)
    })?;
    let array = js.global_value("Array")?;
    let programs_value = if js.is_undefined(programs) {
        js.array(&[])?
    } else {
        programs.clone()
    };
    let grants = js.call(&array, "from", &[programs_value, select])?;
    let native = js.get(&options, "nativeTools")?;
    let native = if js.nullish(&native) { js.array(&[])? } else { native };
    js.call(hooks, "validateNativeGrants", &[grants.clone(), native])?;
    let tools = js.call(
        hooks,
        "modelToolCatalog",
        &[js.get(&options, "tools")?, grants, js.get(&options, "toolChoice")?],
    )?;
    let sections = js.call(hooks, "turnProgramSections", &[options.clone(), programs.clone()])?;
    let retention = js.call(
        hooks,
        "imageRetentionForRun",
        &[options.clone(), js.get(&options, "imageRetention")?],
    )?;
    let copied = overlay(js, options, &[])?;
    for (key, value) in [
        ("imageRetention", retention),
        ("tools", tools),
        ("contextSections", sections),
    ] {
        if js.truthy(&value) {
            js.set(&copied, key, &value)?;
        }
    }
    Ok(copied)
}

fn turn_number<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let entries = js.call(&js.get(options, "history")?, "entries", &[])?;
    let user = js.function(move |[entry, _, _]| {
        let event = js.get(&entry, "event")?;
        if !js.equal(&js.get(&event, "kind")?, &js.string("user")) {
            return Ok(js.boolean(false));
        }
        let source = js.get(&js.get(&js.get(&entry, "event")?, "message")?, "source")?;
        Ok(js.boolean(js.equal(&js.get(&source, "kind")?, &js.string("user"))))
    })?;
    let matching = js.call(&entries, "filter", &[user])?;
    let count = js.numeric(&js.get(&matching, "length")?).unwrap_or_default();
    Ok(js.number(count.max(1.0)))
}

fn tool_state<J: Js>(
    js: J,
    state: &J::Value,
    hooks: &J::Value,
    (options, programs): (&J::Value, &J::Value),
) -> JsResult<J, ()> {
    let callable = if js.equal(&js.get(options, "toolChoice")?, &js.string("none")) {
        false
    } else {
        let names = js.opt_call(&js.get(options, "tools")?, "names", &[])?;
        js.numeric(&js.opt_get(&names, "length")?).is_some_and(|n| n > 0.0)
            || js
                .numeric(&js.opt_get(&js.get(options, "nativeTools")?, "length")?)
                .is_some_and(|n| n > 0.0)
    };
    let results = if js.is_undefined(programs) {
        js.undefined()
    } else {
        js.construct(&js.get(hooks, "ProgramResultStore")?, &[])?
    };
    let dedicated = js.equal(
        &js.opt_get(&js.get(options, "outputFormat")?, "type")?,
        &js.string("json_schema"),
    ) && callable;
    for (key, value) in [
        ("toolCalls", js.number(0.0)),
        ("consecutiveErrors", js.number(0.0)),
        ("actionSteps", js.array(&[])?),
        ("lastRepeat", js.undefined()),
        ("successfulCalls", js.new_instance("Map", &[])?),
        ("recoveredReplanKeys", js.new_instance("Set", &[])?),
        ("callableTools", js.boolean(callable)),
        ("programs", programs.clone()),
        ("programResults", results),
        ("dedicatedFinalOutput", js.boolean(dedicated)),
    ] {
        js.set(state, key, &value)?;
    }
    Ok(())
}

fn start_operation<J: Js>(js: J, options: &J::Value, turn: J::Value) -> JsResult<J> {
    let accounting = js.get(options, "accounting")?;
    if js.nullish(&accounting) {
        return Ok(js.undefined());
    }
    let data = js.record(&[("turn", turn), ("model", js.get(&js.get(options, "config")?, "model")?)])?;
    js.call(
        &accounting,
        "startOperation",
        &[js.string("turn"), js.record(&[("data", data)])?],
    )
}
