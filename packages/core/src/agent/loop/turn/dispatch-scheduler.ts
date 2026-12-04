import type { AgentEvent, ResolvedTurnBounds, TurnHooks, ToolDeclineReason, ExhaustedBudget } from '../types.ts'
import type { TraceRef } from '../../trace/trace.ts'
import type { RunTurnOptions } from './types.ts'
import type { modelRound } from './model-round.ts'
import { scheduleToolCalls } from '../schedule.ts'
import { dispatchQuota } from './dispatch-guards.ts'
import { runHook } from './hooks.ts'
import type { captureProgramGrants } from '../../tool/nested.ts'
import type { ProgramResultStore } from '../../tool/program-results.ts'
import type { prepareDispatch } from './dispatch-preparation.ts'

type SchedulerState = {
  options: RunTurnOptions; turn: number; signal: AbortSignal; root: TraceRef; bounds: ResolvedTurnBounds
  emit: (event: AgentEvent) => Promise<void>
  toolActivity: (awaitsPerson: boolean, active: boolean) => void; finalizeUntil: number | undefined
  finalizeTools: Set<string>; finalizeReason: ExhaustedBudget | undefined
  programs: ReturnType<typeof captureProgramGrants> | undefined
  programCatalog: RunTurnOptions['tools']
  programResults: ProgramResultStore | undefined
}

function optionalDispatch<T>(key: string, value: T | undefined): Record<string, T> {
  return value === undefined ? {} : { [key]: value }
}

export async function dispatchRoundTools(
  state: SchedulerState, prepared: ReturnType<typeof prepareDispatch>,
  round: Awaited<ReturnType<typeof modelRound>>, step: number,
) {
  const { options, turn, signal, root, bounds, emit, toolActivity, finalizeUntil,
    finalizeTools, finalizeReason, programs, programResults, programCatalog } = state
  const { guardDeclined, budgetIsAWall, remaining, declineReason, recover,
    repeatedLimitBeforeDispatch, individuallyRepeatedCallIds } = prepared
  if (options.tools === undefined) throw new Error('tool dispatch requires a tool catalog')
  return scheduleToolCalls({
      calls: round.calls, catalog: options.tools, history: options.history,
      position: { turn, step,
        ...(options.accounting === undefined ? {} : { runId: options.accounting.runId }),
        ...(options.trace?.conversationId === undefined ? {} : { conversationId: options.trace.conversationId }),
      }, signal, parentTrace: root,
      maxParallel: bounds.maxParallel,
      dispatchLimit: dispatchQuota(guardDeclined === true, budgetIsAWall, remaining, round.calls.length),
      declineReason,
      maxResultBytes: bounds.maxToolResultBytes,
      ...optionalDispatch('toolErrorRendering', options.toolErrorRendering),
      maxResultTokens: bounds.maxToolResultTokens,
      resultOverflow: bounds.toolResultOverflow,
      ...optionalDispatch('spillStore', options.spillStore),
      ...optionalDispatch('maxDurationMs', finiteOrUndefined(bounds.maxToolDurationMs)),
      teardownTimeoutMs: bounds.toolTeardownTimeoutMs,
      ...optionalDispatch('logger', options.logger),
      ...optionalDispatch('interceptors', options.interceptors),
      ...optionalDispatch('approvals', options.approvals),
      ...optionalDispatch('accounting', options.accounting),
      emit,
      ...optionalDispatch('recover', recover),
      ...options.hooks?.checkpoint === undefined ? {} : {
        checkpoint: (context: Parameters<NonNullable<TurnHooks['checkpoint']>>[0]) => runHook(
          Promise.resolve(options.hooks?.checkpoint?.(context)), options, signal, { name: 'checkpoint' },
        ),
      },
    }, {
      onToolActivity: toolActivity,
      admissionLimit: dispatchQuota(guardDeclined === true, budgetIsAWall, remaining, 'unbounded'),
      // In the finalize window even an always-reachable tool (asking a person,
      // messaging a teammate) would start work the spent budget cannot finish.
      ...finalizeUntil === undefined ? {} : {
        restrict: (call: typeof round.calls[number]): ToolDeclineReason | undefined =>
          finalizeTools.has(call.toolName) ? undefined : finalizeReason ?? 'steps',
      },
      ...guardDeclined || !repeatedLimitBeforeDispatch ? {} : {
        decline: (call: typeof round.calls[number]): ToolDeclineReason | undefined =>
          individuallyRepeatedCallIds.has(String(call.callId)) ? 'repeated-tool-call' : undefined,
      },
      ...optionalDispatch('programCatalog', programCatalog),
      ...optionalDispatch('programs', programs),
      ...optionalDispatch('programResults', programResults),
    })

}

/** Infinity is the resolved form of an unset opt-in limit; timers take none instead. */
function finiteOrUndefined(value: number): number | undefined {
  return Number.isFinite(value) ? value : undefined
}
