use super::{Js, JsResult};
use crate::execution::reminders::{ToolReminderBudget, step_reminder_due, token_notice, token_reminder_cursor};

pub(super) fn turn<J: Js>(js: J, ctx: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let used = js.call(hooks, "turnBudgetTokens", &[js.get(ctx, "modelCallReports")?])?;
    let limit = js.get(&js.get(ctx, "bounds")?, "maxTotalTokens")?;
    if !js.equal(&limit, &js.string("auto")) && !js.is_undefined(&used) {
        let maximum = number(js, ctx, "maxTotalTokens")?;
        let used = js.numeric(&used).unwrap_or(f64::NAN);
        let cursor = token_reminder_cursor(maximum, used, number(js, ctx, "tokenRemindersSent")?);
        if cursor > number(js, ctx, "tokenRemindersSent")? {
            js.set(ctx, "tokenRemindersSent", &js.number(cursor))?;
            let text = token_notice(maximum, used, cursor);
            append(js, ctx, hooks, ("tool-loop-token-guard", &text))?;
        }
    }
    if js.truthy(&js.get(ctx, "stepReminderSent")?) || !js.is_undefined(&js.get(ctx, "finalizeUntil")?) {
        return Ok(js.undefined());
    }
    let remaining = || {
        let max = number(js, ctx, "maxSteps")?;
        let used = js.call(ctx, "workSteps", &[])?;
        Ok(max - js.numeric(&used).unwrap_or(f64::NAN))
    };
    let steps = js.call(ctx, "workSteps", &[])?;
    if step_reminder_due(js.numeric(&steps).unwrap_or(f64::NAN), remaining)? {
        js.set(ctx, "stepReminderSent", &js.boolean(true))?;
        let left = display(js, remaining()?)?;
        let text = format!(
            "{left} work steps remain. Finish essential verification, update any task list honestly, \
             and submit the result if required. Summarize findings, evidence, and unfinished work; \
             do not start new exploration."
        );
        append(js, ctx, hooks, ("tool-loop-step-guard", &text))?;
    }
    Ok(js.undefined())
}

fn display<J: Js>(js: J, number: f64) -> JsResult<J, String> {
    Ok(js
        .text(&js.global_call("String", &[js.number(number)])?)
        .unwrap_or_default())
}

fn append<J: Js>(js: J, ctx: &J::Value, hooks: &J::Value, (producer, text): (&str, &str)) -> JsResult<J, ()> {
    let history = js.get(&js.get(ctx, "options")?, "history")?;
    let source = js.record(&[("kind", js.string("app")), ("producer", js.string(producer))])?;
    let block = js.record(&[("type", js.string("text")), ("text", js.string(text))])?;
    let input = js.record(&[("source", source), ("content", js.array(&[block])?)])?;
    let message = js.call(hooks, "createUserMessage", &[input])?;
    js.call(
        &history,
        "append",
        &[js.record(&[("kind", js.string("user")), ("message", message)])?],
    )?;
    Ok(())
}

pub(super) fn tool<J: Js>(js: J, ctx: &J::Value) -> JsResult<J> {
    let thresholds = js.get(ctx, "budgetReminders")?;
    let thresholds = js
        .elements(&thresholds)?
        .iter()
        .map(|value| js.numeric(value).unwrap_or(f64::NAN))
        .collect::<Vec<_>>();
    let budget = ToolReminderBudget {
        limit: number(js, ctx, "maxToolCalls")?,
        used: number(js, ctx, "toolCalls")?,
        sent: number(js, ctx, "budgetRemindersSent")?,
        overdue_sent: number(js, ctx, "overBudgetNoticesSent")?,
        hard_limit: js.truthy(&js.get(ctx, "budgetIsAWall")?),
    };
    let cursor = budget.next_cursor(&thresholds);
    let maximum = display(js, budget.limit)?;
    let text = if cursor > 0.0 {
        js.set(ctx, "budgetRemindersSent", &js.number(cursor))?;
        let remaining = display(js, budget.limit - budget.used)?;
        let end = if js.truthy(&js.get(ctx, "budgetIsAWall")?) {
            " verification. When the budget runs out no further work call will run, so \
             finish with what you can still verify."
        } else {
            " verification. Past the budget you are expected to be wrapping up, not opening new lines of work."
        };
        format!(
            "Tool budget: {remaining} of {maximum} calls remain in this turn. Stop broad exploration, \
                 make the necessary edits, and reserve calls for{end}"
        )
    } else if cursor < 0.0 {
        js.set(ctx, "overBudgetNoticesSent", &js.number(-cursor))?;
        let used = display(js, budget.used)?;
        format!(
            "Tool budget spent: {used} calls made against a budget of {maximum}. Do not start new substantive work. \
                 Finish what is in flight, verify what you can, and answer — \
                 stating plainly what is unverified or unfinished."
        )
    } else {
        return Ok(js.undefined());
    };
    js.call(ctx, "appendBudgetNotice", &[js.string(&text)])?;
    Ok(js.undefined())
}

fn number<J: Js>(js: J, ctx: &J::Value, key: &str) -> JsResult<J, f64> {
    Ok(js.numeric(&js.get(ctx, key)?).unwrap_or(f64::NAN))
}
