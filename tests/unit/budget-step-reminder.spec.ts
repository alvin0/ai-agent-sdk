import { expect, it } from 'vitest'
import {
  type BudgetReminderContext, remindTurnBudgets,
} from '../../packages/core/src/agent/loop/turn/budget-reminders.ts'

it('samples work in order and observes the latest count in its one history reminder', () => {
  const reads: string[] = []
  const sampled = [1, 3, 4]
  const reminders: string[] = []
  const host = {
    bounds: { maxTotalTokens: 'auto' }, modelCallReports: [], stepReminderSent: false, tokenRemindersSent: 0,
    finalizeUntil: undefined,
    get maxSteps() { reads.push('limit'); return 5 },
    workSteps() { reads.push('work'); return sampled.shift()! },
    options: { history: { append: (value: { message: { content: readonly { text: string }[] } }) => {
      reminders.push(value.message.content[0]!.text)
    } } },
  }
  remindTurnBudgets(host as unknown as BudgetReminderContext)
  expect(reads).toEqual(['work', 'limit', 'work', 'limit', 'work'])
  expect(reminders).toHaveLength(1)
  expect(reminders[0]).toMatch(/^1 work steps remain/)
  expect(host.stepReminderSent).toBe(true)

  remindTurnBudgets(host as unknown as BudgetReminderContext)
  expect(reads).toHaveLength(5)
  expect(reminders).toHaveLength(1)
})

it('skips the remaining-work accessor before progress and preserves exceptions once reached', () => {
  const sentinel = new Error('read limit')
  let steps = 0
  const host = {
    bounds: { maxTotalTokens: 'auto' }, modelCallReports: [], stepReminderSent: false, tokenRemindersSent: 0,
    finalizeUntil: undefined,
    get maxSteps(): never { throw sentinel },
    workSteps: () => steps,
  } as unknown as BudgetReminderContext
  expect(() => remindTurnBudgets(host)).not.toThrow()
  steps = 1
  let thrown: unknown
  try { remindTurnBudgets(host) } catch (error) { thrown = error }
  expect(thrown).toBe(sentinel)
  expect(host.stepReminderSent).toBe(false)
})
