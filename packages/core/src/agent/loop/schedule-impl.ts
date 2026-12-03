import { detachedFrozen } from '../../primitives/index.ts'
import { getRustRuntime } from '../../internal/rust-runtime/index.ts'
import { timeoutValue } from '../../platform/config.ts'
import type { ToolExecutionResult } from '../tool/definition.ts'
import { prepareToolCall, type ToolCallRequest } from '../tool/pipeline.ts'
import { createToolAdmission } from './admission.ts'
import { validPrograms, type StepRuntime } from './program.ts'
import { start, dispatchExclusive, drainSegment } from './schedule-dispatch.ts'
import { commit } from './schedule-commit.ts'
import type { Slot } from './schedule-types.ts'
import type { RunToolCallsOptions, ToolCallsOutcome, InternalScheduleOptions } from './schedule.ts'
import { compatibilityScheduleAction, scheduleActions, scheduleMode, scheduleModes,
  type ScheduleDecision } from './schedule-action.ts'

export function createScheduleContext(
  options: RunToolCallsOptions, internal: InternalScheduleOptions,
): ScheduleContext {
  const maxParallel = positiveInteger(options.maxParallel ?? 8, 'maxParallel')
  const maxResultBytes = positiveInteger(options.maxResultBytes ?? 4 * 1024 * 1024, 'maxResultBytes')
  // No default tool-step deadline; a tool's own timeoutMs or the caller's opt-in limit bounds it.
  const maxDurationMs = options.maxDurationMs === undefined
    ? undefined : timeoutValue(positiveInteger(options.maxDurationMs, 'maxDurationMs'))
  const teardownTimeoutMs = positiveInteger(options.teardownTimeoutMs ?? 30_000, 'teardownTimeoutMs')
  const admissionLimit = internal.admissionLimit ?? Math.max(0, options.dispatchLimit ?? options.calls.length)
  const programs = validPrograms(internal.programs)
  const action = getRustRuntime()?.toolScheduleAction ?? compatibilityScheduleAction
  const admission = createToolAdmission(admissionLimit)
  const step: StepRuntime = {
    admission, maxDurationMs, teardownTimeoutMs, maxResultBytes,
    programCatalog: internal.programCatalog ?? options.catalog,
    programs, programResults: internal.programResults,
  }
  return { options, internal, step, maxParallel, maxResultBytes, action }
}

export function scheduleOutcome(state: ScheduleState, budgeted: number): ToolCallsOutcome {
  return { results: Object.freeze(state.results), concluded: state.concludedBy !== undefined,
    ...state.concludedBy === undefined ? {} : { concludedBy: state.concludedBy },
    dispatched: state.dispatched, budgeted, declined: state.declined }
}

export interface ScheduleState {
  readonly results: ToolExecutionResult[]
  dispatched: number
  declined: number
  concludedBy: string | undefined
}

interface ScheduleProgress {
  readonly nextIndex: number
  readonly results: readonly ToolExecutionResult[]
  readonly dispatched: number
  readonly declined: number
  readonly concludedBy?: string
  readonly carried?: ReturnType<typeof prepareToolCall>
}

export interface ScheduleContext {
  readonly options: RunToolCallsOptions
  readonly internal: InternalScheduleOptions
  readonly step: StepRuntime
  readonly maxResultBytes: number
  readonly maxParallel: number
  readonly action: ScheduleDecision
}

export function applyProgress(state: ScheduleState, progress: ScheduleProgress): void {
  state.results.push(...progress.results)
  state.dispatched += progress.dispatched
  state.declined += progress.declined
  if (state.concludedBy === undefined) state.concludedBy = progress.concludedBy
}

export async function runExclusive(
  context: ScheduleContext,
  call: ToolCallRequest,
  index: number,
  prepared: ReturnType<typeof prepareToolCall>,
): Promise<ScheduleProgress> {
  const { slot, result } = await dispatchExclusive(context.options, prepared, context.step, context.internal)
  const concludedBy = slot.program?.concludedBy ?? (result.concludesTurn ? call.toolName : undefined)
  return {
    nextIndex: index + 1,
    results: [result],
    dispatched: slot.dispatched ? 1 : 0,
    declined: slot.declined === true ? 1 : 0,
    ...concludedBy === undefined ? {} : { concludedBy },
  }
}

export async function runParallel(
  context: ScheduleContext,
  calls: readonly ToolCallRequest[],
  startIndex: number,
  prepared: ReturnType<typeof prepareToolCall>,
): Promise<ScheduleProgress> {
  const segment: Slot[] = []
  const segmentAbort = new AbortController()
  const segmentOptions = {
    ...context.options,
    signal: AbortSignal.any([context.options.signal, segmentAbort.signal]),
  }
  let filled: FilledSegment
  try {
    filled = await fillParallelSegment({ options: segmentOptions, calls, startIndex, prepared, segment, context })
  } catch (error: unknown) {
    segmentAbort.abort(error)
    await drainSegment(context.options, segment, context.maxResultBytes)
    throw error
  }
  const { index, carried } = filled
  const progress = await commitSegment({ options: context.options, segment, nextIndex: index, segmentAbort,
    maxResultBytes: context.maxResultBytes })
  return { ...progress, ...(carried === undefined ? {} : { carried }) }
}

interface ParallelFillContext {
  readonly options: RunToolCallsOptions
  readonly calls: readonly ToolCallRequest[]
  readonly startIndex: number
  readonly prepared: ReturnType<typeof prepareToolCall>
  readonly segment: Slot[]
  readonly context: ScheduleContext
}

interface FilledSegment {
  readonly index: number
  readonly carried?: ReturnType<typeof prepareToolCall>
}

async function fillParallelSegment(context: ParallelFillContext): Promise<FilledSegment> {
  const { options, calls, segment, context: schedule } = context
  let index = context.startIndex
  let nextPrepared = context.prepared
  do {
    segment.push(await start(options, nextPrepared, schedule.step, schedule.internal))
    index++
    const nextCall = calls[index]
    if (nextCall === undefined || schedule.action(scheduleModes.unprepared, segment.length,
      calls.length - index, schedule.maxParallel) !== scheduleActions.prepare) return { index }
    nextPrepared = prepare(options, nextCall)
  } while (schedule.action(scheduleMode(nextPrepared.mode), segment.length,
    calls.length - index, schedule.maxParallel) === scheduleActions.parallel)
  return { index, carried: nextPrepared }
}

interface CommitSegmentContext {
  readonly options: RunToolCallsOptions
  readonly segment: readonly Slot[]
  readonly nextIndex: number
  readonly segmentAbort: AbortController
  readonly maxResultBytes: number
}

async function commitSegment(context: CommitSegmentContext): Promise<ScheduleProgress> {
  const { options, segment, nextIndex, segmentAbort, maxResultBytes } = context
  const results: ToolExecutionResult[] = []
  let fatal: unknown
  let hasFatal = false
  let concludedBy: string | undefined
  for (const slot of segment) {
    try {
      const result = await commit(options, slot, maxResultBytes)
      results.push(result)
      if (concludedBy === undefined && !result.isError && result.concludesTurn) concludedBy = slot.call.toolName
    } catch (error: unknown) {
      if (!hasFatal) fatal = error
      hasFatal = true
      segmentAbort.abort(error)
    }
  }
  if (hasFatal) throw fatal
  return {
    nextIndex,
    results,
    dispatched: segment.filter(slot => slot.dispatched).length,
    declined: segment.filter(slot => slot.declined === true).length,
    ...(concludedBy === undefined ? {} : { concludedBy }),
  }
}

export function prepare(options: RunToolCallsOptions, call: ToolCallRequest) {
  return prepareToolCall({
    publicErrorsOnly: options.publicErrorsOnly,
    catalog: options.catalog, call, position: options.position, signal: options.signal,
    ...(options.logger === undefined ? {} : { logger: options.logger }),
    ...options.interceptors === undefined ? {} : { interceptors: options.interceptors },
    ...options.approvals === undefined ? {} : { approvals: options.approvals },
  })
}

export function immutableCall(call: ToolCallRequest): ToolCallRequest {
  if (typeof call.callId !== 'string' || call.callId.length === 0
    || typeof call.toolName !== 'string' || call.toolName.length === 0
    || typeof call.rawArguments !== 'string') {
    throw new TypeError('tool call identity, name, and raw arguments must be strings')
  }
  return detachedFrozen(call)
}

function positiveInteger(value: number, name: string): number {
  if (!Number.isInteger(value) || value < 1) throw new RangeError(`${name} must be a positive integer`)
  return value
}
