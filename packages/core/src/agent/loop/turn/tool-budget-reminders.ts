import { getRustRuntime } from '../../../internal/rust-runtime/index.ts'

export type ToolBudgetReminderContext = {
  maxToolCalls: number; toolCalls: number; budgetReminders: number[]; budgetIsAWall: boolean
  budgetRemindersSent: number; overBudgetNoticesSent: number; appendBudgetNotice: (text: string) => void
}

const reminderInputs = new WeakMap<readonly number[], Float64Array>()

function reminderCursor(ctx: ToolBudgetReminderContext): number {
  const binding = getRustRuntime()
  if (binding !== undefined) {
    let inputs = reminderInputs.get(ctx.budgetReminders)
    if (inputs === undefined && ctx.budgetReminders.every(value => typeof value === 'number')) {
      // The turn owns this detached array. Reuse its numeric representation across rounds.
      inputs = new Float64Array(4 + ctx.budgetReminders.length)
      inputs.set(ctx.budgetReminders, 4)
      reminderInputs.set(ctx.budgetReminders, inputs)
    }
    if (inputs !== undefined) {
      inputs[0] = ctx.maxToolCalls
      inputs[1] = ctx.toolCalls
      inputs[2] = ctx.budgetRemindersSent
      inputs[3] = ctx.overBudgetNoticesSent
      return binding.toolReminderCursor(inputs, ctx.budgetIsAWall)
    }
  }
  const remaining = Math.max(0, ctx.maxToolCalls - ctx.toolCalls)
  const crossed = ctx.budgetReminders.filter(threshold => remaining <= threshold).length
  if (crossed > ctx.budgetRemindersSent && remaining > 0) return crossed
  if (!ctx.budgetIsAWall && remaining === 0) {
    const window = Math.floor(ctx.toolCalls / ctx.maxToolCalls)
    if (window > ctx.overBudgetNoticesSent) return -window
  }
  return 0
}

export function remindToolBudget(ctx: ToolBudgetReminderContext): void {
  const cursor = reminderCursor(ctx)
  if (cursor > 0) {
    ctx.budgetRemindersSent = cursor
    const remaining = ctx.maxToolCalls - ctx.toolCalls
    ctx.appendBudgetNotice(
      `Tool budget: ${remaining} of ${ctx.maxToolCalls} calls remain in this turn.`
      + ' Stop broad exploration, make the necessary edits, and reserve calls for'
      + (ctx.budgetIsAWall
        ? ' verification. When the budget runs out no further work call will run, so'
          + ' finish with what you can still verify.'
        : ' verification. Past the budget you are expected to be wrapping up, not'
          + ' opening new lines of work.'),
    )
  } else if (cursor < 0) {
    ctx.overBudgetNoticesSent = -cursor
    ctx.appendBudgetNotice(
      `Tool budget spent: ${ctx.toolCalls} calls made against a budget of ${ctx.maxToolCalls}.`
      + ' Do not start new substantive work. Finish what is in flight, verify what you'
      + ' can, and answer — stating plainly what is unverified or unfinished.',
    )
  }
}
