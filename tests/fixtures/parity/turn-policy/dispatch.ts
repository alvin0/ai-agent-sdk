import { prepareDispatch } from '../../../../packages/core/src/agent/loop/turn/dispatch-preparation.ts'
import { resolveBounds } from '../../../../packages/core/src/agent/loop/turn/config.ts'
import { ToolCallId } from '../../../../packages/core/src/primitives/brand.ts'
import type { RoundResult, RunTurnOptions } from '../../../../packages/core/src/agent/loop/turn/types.ts'
import { requireRustRuntime } from '../../../../packages/core/src/internal/rust-runtime/index.ts'
import { utf16Units } from '../../../../packages/core/src/primitives/utf16.ts'

const repeatKey = (call: RoundResult['calls'][number]) =>
  `${call.toolName}:${requireRustRuntime().toolArgumentFingerprint(utf16Units(call.rawArguments.trim()))}`

export const dispatchSeed = 0x7d22a4a5

export function replayDispatch(seed: number) {
  let random = seed
  const next = (modulus: number) => {
    random = (Math.imul(random, 1664525) + 1013904223) >>> 0
    return (random >>> 10) % modulus
  }
  return Array.from({ length: 24 }, (_, index) => {
    const calls: RoundResult['calls'] = Array.from({ length: 1 + next(3) }, (_, slot) => ({
      callId: ToolCallId(`call-${index}-${slot}`),
      toolName: ['work', 'ask', 'check'][next(3)]!,
      rawArguments: next(3) === 0 ? '{ "x": 1 }' : '{"x":1}',
    }))
    const keys = calls.map(repeatKey)
    const [priorKey] = keys
    const priorCount = 1 + next(4)
    const toolCalls = next(8)
    const elapsed = next(12)
    const maxTurnDurationMs = next(2) ? 8 : 20
    const finalizeUntil = next(5) === 0 ? 4 : undefined
    const finalizeReason = finalizeUntil === undefined ? undefined : 'steps' as const
    const actions = Array.from({ length: next(4) }, () => keys.join('|'))
    const bounds = resolveBounds({
      maxToolCalls: 1 + next(6), onExhausted: next(2) ? 'stop' : 'continue',
      repeatToolLimit: 3 + next(3), toolCycleLimit: 2 + next(3),
    })
    const usageRequired = next(5) === 0 ? true : undefined
    const round = { calls, usageRequired } as RoundResult
    const tools = { get: (name: string) => ({ budgetExempt: name === 'ask' }) }
    const result = prepareDispatch({
      options: { tools } as unknown as RunTurnOptions,
      bounds, toolCalls, successfulCalls: new Map(), lastRepeat: priorKey === undefined ? undefined : {
        count: priorCount, key: priorKey, callId: 'prior-call', succeeded: true,
      },
      actionSteps: actions, modelCallReports: [], maxTotalTokens: Infinity,
      finalizeUntil, finalizeReason, timeSpent: () => elapsed, maxTurnDurationMs,
    }, round)
    const { recover, recoveredCallIds, individuallyRepeatedCallIds, keys: _keys, ...output } = result
    const unboundedAdmission = !result.guardDeclined && !result.budgetIsAWall
    const admissionLimit = result.guardDeclined ? 0 : result.budgetIsAWall ? result.remaining : null
    return {
      input: {
        keys, callCount: calls.length, ids: calls.map(call => String(call.callId)), actions, priorCount, priorKey,
        maxCalls: bounds.maxToolCalls, toolCalls, repeatLimit: bounds.repeatToolLimit,
        cycleLength: bounds.maxToolCycleLength, cycleLimit: bounds.toolCycleLimit,
        finalizing: finalizeUntil !== undefined, maxDuration: maxTurnDurationMs,
        usageRequired: Boolean(usageRequired), finalizeReason, onExhausted: bounds.onExhausted,
      },
      host: { tokens: result.budgetTokens ?? null, time: elapsed, exempt: calls.map(call => call.toolName === 'ask') },
      output: {
        dispatchLimit: unboundedAdmission ? calls.length : admissionLimit, admissionLimit, unboundedAdmission,
        restrictFinalization: finalizeUntil !== undefined,
        declineRepeated: !result.guardDeclined && result.repeatedLimitBeforeDispatch,
        ...(output as object), projectedCycle: result.projectedCycle ?? null, budgetTokens: result.budgetTokens ?? null,
        repeatedIds: [...individuallyRepeatedCallIds], recovery: recover !== undefined,
      },
    }
  })
}
