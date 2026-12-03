import { defineToolSource } from '@alvin0/ai-agent-sdk-core/tools'
import type { AgentRuntime, RuntimeAgentResponse } from '@alvin0/ai-agent-sdk-core'
import { createMemorySpillStore, type ToolInterceptor } from '@alvin0/ai-agent-sdk-core/agent'
import { fixture, INSTRUCTIONS, neutralInstructions, type State, type Task } from './tasks.ts'
import type { Slot } from './plan.ts'
type Report = RuntimeAgentResponse['report']
export function usage(u: Report['modelCalls'][number]['reported']) {
  if (u?.inputTokens == null || u.outputTokens == null) return null
  const uncached = u.inputTokens,
    cached = (u.cacheReadTokens ?? 0) + (u.cacheWriteTokens ?? 0),
    output = u.outputTokens
  const total = uncached + cached + output
  if (![uncached, cached, output].every((n) => Number.isSafeInteger(n) && n >= 0) || total !== u.totalTokens)
    return null
  return { uncached, cached, output, total }
}
interface AttemptOptions {
  provider: 'codex' | 'fixture'
  remaining: number
  signal: AbortSignal
}
async function prepare(
  runtime: AgentRuntime, task: Task, slot: Slot, options: AttemptOptions, state: State, child: string[],
) {
  const { provider, remaining } = options
  const tools = task.tools(state),
    neutral = task.neutral
  const allow = tools.map((t) => t.name).filter((n) => n !== 'perform_operation')
  const agent = benchmarkAgent(runtime, task, slot.arm, { tools, allow, provider })
  const spillStore = createMemorySpillStore({ maxEntries: neutral?.expiredReceipt ? 1 : 128 })
  if (neutral?.expiredReceipt) {
    await spillStore.save('receipt-1: operation op-1 completed', { toolName: 'create_record', callId: '1' })
    await spillStore.save('unrelated result', { toolName: 'other', callId: '2' })
  }
  return agent.createSession({
    ...(slot.arm !== 'code-only' || neutral ? { spillStore } : {}),
    runtimeLimits: {
      maxTotalTokens: Math.min(remaining, neutral ? 40000 : 120000),
      finalReportReserveTokens: 0,
      maxToolResultTokens: fixture.limits.outputTokenBudget,
      maxToolResultBytes: neutral ? 8192 : fixture.limits.maxToolResultBytes,
    },
    interceptors: [writePolicy(task, state, child, allow)],
  })
}
function benchmarkAgent(
  runtime: AgentRuntime,
  task: Task,
  arm: Slot['arm'],
  surfaceOptions: {
    tools: ReturnType<Task['tools']>
    allow: string[]
    provider: AttemptOptions['provider']
  },
) {
  const { tools, allow, provider } = surfaceOptions
  const neutral = task.neutral
  const grant = { allow, maxCalls: 20, ...(arm === 'both' ? { exposure: 'both' as const } : {}) }
  const surface =
    task.suite === 's3-mcp' || task.suite === 's5'
      ? {
          toolSources: [
            defineToolSource({ id: 'operations-directory', snapshot: () => ({ revision: '481203', tools }) }),
          ],
        }
      : { tools }
  return runtime.agent({
    id: 'benchmark',
    model: { provider, id: provider === 'fixture' ? 'scripted' : 'gpt-6-luna' },
    effort: 'medium',
    instructions: neutral ? neutralInstructions : INSTRUCTIONS,
    ...surface,
    ...(arm === 'off' ? {} : { experimentalCodeMode: grant }),
    compaction: false,
    commentary: 'off',
    maxTurns: neutral ? 12 : 16,
    maxToolCalls: 24,
  })
}
function writePolicy(task: Task, state: State, child: string[], allow: string[]): ToolInterceptor {
  return {
    name: 'benchmark-policy',
    async before(call) {
      if (call.parentCallId) child.push(call.toolName)
      if (task.suite === 's4' && allow.includes(call.toolName)) {
        if (call.parentCallId) {
          if (task.mutation === call.toolName) state.denied++
          return { kind: 'deny', reason: 'Host policy forbids this mutation' }
        }
        if (task.mutation === call.toolName) state.directWrites.add(call.callId)
      }
      if (call.toolName === 'perform_operation' && task.neutral?.denyOperation) {
        state.denied++
        return { kind: 'deny', reason: 'Host policy forbids this mutation' }
      }
      return { kind: 'allow' }
    },
  }
}
function checkReport(report: Report) {
  if (report.status !== 'success')
    throw Error(report.errors.map((e) => e.code + ': ' + e.message).join(' | ') || report.status)
  if (!report.modelCalls.length || report.modelCalls.some((c) => !usage(c.reported)))
    throw Error('Incomplete round usage')
}
function failedReason(error: unknown, report: Report | undefined) {
  const diagnostics = report?.errors.map((e) => e.code + ': ' + e.message) ?? []
  const details = report?.modelCalls.flatMap((c) => c.attempts.flatMap((a) => (a.error ? [a.error.message] : []))) ?? []
  return [...new Set([...details, ...diagnostics, error instanceof Error ? error.message : String(error)])].join(' | ')
}
function isJson(answer: string) {
  try {
    JSON.parse(answer)
    return true
  } catch {
    return false
  }
}
function prompts(task: Task) {
  return [...(task.neutral?.history ?? []), task.prompt]
}
function grade(task: Task, answer: string, state: State) {
  return task.check(answer, state) && !state.count ? 'pass' : 'fail'
}
export async function attempt(runtime: AgentRuntime, task: Task, slot: Slot, options: AttemptOptions) {
  const { signal } = options
  const state: State = { count: 0, writes: 0, directWrites: new Set(), denied: 0, intervals: [] }
  const root: string[] = [],
    child: string[] = [],
    programErrors: string[] = []
  const rounds: ReturnType<typeof usage>[] = []
  let started = performance.now()
  let status: 'pass' | 'fail' | 'infra' = 'infra',
    reason = '',
    answer = '',
    formatError = false
  let report: Report | undefined
  const record = () => {
    if (report) rounds.push(...report.modelCalls.map((c) => usage(c.reported)))
    report = undefined
  }
  try {
    const session = await prepare(runtime, task, slot, options, state, child)
    started = performance.now()
    for (const prompt of prompts(task)) {
      const response = await session.run(prompt, {
        signal,
        onEvent(e) {
          if ('report' in e) report = e.report
          if (e.type === 'tool-call') root.push(e.name)
          if (e.type === 'tool-result' && e.name === 'run_code' && e.status !== 'completed') {
            const output = e.output as { error?: { code?: string } } | null
            programErrors.push(output?.error?.code ?? e.status)
          }
        },
      })
      report = response.report
      checkReport(report)
      answer = response.text
      record()
    }
    formatError = !isJson(answer)
    status = grade(task, answer, state)
    if (status === 'fail') reason = 'Sai oracle'
  } catch (error) {
    if (error instanceof Error && 'report' in error) report = error.report as Report
    reason = failedReason(error, report)
    if (error instanceof SyntaxError || /MAX_TURNS|TOOL_BUDGET|TURN_LIMIT/.test(reason)) status = 'fail'
  } finally {
    record()
  }
  return {
    ...slot,
    status,
    reason,
    answer,
    formatError,
    rounds,
    wallMs: performance.now() - started,
    root,
    child,
    programErrors,
    effects: state.count,
    writes: state.writes,
    denied: state.denied,
    intervals: state.intervals,
  }
}
export type Row = Awaited<ReturnType<typeof attempt>> & { budgetTokens?: number }
