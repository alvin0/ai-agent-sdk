import assert from 'node:assert/strict'
import { appendFileSync, existsSync, mkdirSync, writeFileSync } from 'node:fs'
import { createAgentRuntime, type AgentRuntime, type RuntimeAgentResponse } from '@alvin0/ai-agent-sdk-core'
import { codexNodeProviderPlugin } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { createCodeModeTool } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { fixture, grade, INSTRUCTIONS, promptOf, toolsFor } from '../b/fixture.ts'
import { createMemorySpillStore } from '@alvin0/ai-agent-sdk-core/agent'
import { allow } from '../b/surface.ts'

const model = 'gpt-6.2-astra'
const ceiling = 200_000
const taskIds = ['FILTER-1', 'FILTER-2', 'JOIN-1', 'JOIN-2', 'CONTROL-1', 'CONTROL-2', 'CONTROL-3']
const kill = 'artifacts/spikes/CODE_MODE_KILL'
const controller = new AbortController()
function guard() {
  if (existsSync(kill)) controller.abort(new Error('CODE_MODE_KILL'))
  controller.signal.throwIfAborted()
}
guard()
const dir = 'artifacts/spikes/code-mode-e-' + new Date().toISOString().replace(/[:.]/gu, '-')
mkdirSync(dir)
console.log(dir)
const codeGrant = { tool: 'execute_program', allow, maxCalls: fixture.limits.programCallCap, exposure: 'code-only' as const }
const executor = createQuickJsCodeExecutor()
const codeTool = createCodeModeTool({ executor, name: codeGrant.tool, limits: { wallMs: fixture.limits.wallClockMs } })
const rows: Awaited<ReturnType<typeof attempt>>[] = []
let spent = 0
let schemas: string[][] = []
let transportError: string | undefined
const provider = codexNodeProviderPlugin({
  requestTimeoutMs: 180_000, streamIdleTimeoutMs: 90_000, retryPolicy: { mode: 'normal', maxRetries: 0 },
  async fetch(url, init) {
    guard()
    if (new URL(String(url)).pathname.endsWith('/responses')) {
      const body = JSON.parse(String(init?.body))
      assert.equal(body.model, model)
      assert.equal(body.reasoning?.effort, 'medium')
      schemas.push(body.tools.map((tool: { name: string }) => tool.name))
    }
    try { return await fetch(url, init) }
    catch (error) {
      const cause = error instanceof Error ? error.cause : undefined
      transportError = cause instanceof Error ? cause.message : String(error)
      throw error
    }
  },
})

async function attempt(runtime: AgentRuntime, task: typeof fixture.tasks[number], arm: string) {
  transportError = undefined
  schemas = []
  const effects = { count: 0 }
  const children = toolsFor([], effects).filter(tool => codeGrant.allow.includes(tool.name))
  const off = arm === 'OFF'
  // D's OFF arm advertised spill retrieval. Its CODE-ONLY arm exposed only execute_program.
  const options = off ? { spillStore: createMemorySpillStore({ maxEntries: 128 }) } : { experimentalPrograms: [codeGrant] }
  const agent = runtime.agent({
    id: 'worker-e', model: { provider: 'codex', id: model }, effort: 'medium', instructions: INSTRUCTIONS,
    tools: off ? children : [...children, codeTool], commentary: 'off', compaction: false,
    maxTurns: 16, maxToolCalls: fixture.limits.rootToolCalls,
  })
  const session = agent.createSession({ ...options, runtimeLimits: {
    maxTotalTokens: Math.min(120_000, ceiling - spent), maxToolResultTokens: fixture.limits.outputTokenBudget,
    maxToolResultBytes: fixture.limits.maxToolResultBytes,
  } })
  let codeToolCalls = 0
  let report: RuntimeAgentResponse['report'] | undefined
  let status = 'infra-failed', reason = ''
  try {
    const result = await session.run(promptOf(task), {
      signal: AbortSignal.any([controller.signal, AbortSignal.timeout(180_000)]),
      onEvent(event) {
        if (event.type === 'tool-call' && event.name === codeTool.name) codeToolCalls++
        if ('report' in event) report = event.report
      },
    })
    report = result.report
    if (report.status !== 'success') throw Error(report.errors.map(e => e.message).join(' | ') || report.status)
    const expected = off ? [...codeGrant.allow, 'read_tool_output'] : [codeTool.name]
    assert.ok(schemas.length)
    for (const names of schemas) assert.deepEqual(names.toSorted(), expected.toSorted())
    const graded = grade(task, result.text, effects.count)
    status = graded.passed ? 'pass' : 'fail'
    reason = graded.passed ? '' : graded.reason
  } catch (error) {
    const details = report?.modelCalls.flatMap(call => call.attempts.flatMap(attempt =>
      attempt.error ? [attempt.error.code + ' ' + attempt.error.message] : []))
    reason = [transportError, ...(details ?? []), String(error)].filter(Boolean).join(' | ').split('\n')[0] ?? ''
  }
  const usage = report?.usage?.reported
  if (status !== 'infra-failed' && ![usage?.inputTokens, usage?.outputTokens, usage?.totalTokens].every(Number.isSafeInteger)) {
    status = 'infra-failed'
    reason = 'Missing usage'
  }
  return { task: task.id, arm, repeat: 1, status, reason, schemasRound1: schemas[0] ?? null, codeToolCalls,
    uncachedInput: usage?.inputTokens ?? null, output: usage?.outputTokens ?? null, total: usage?.totalTokens ?? null }
}

function summarize(stop: string) {
  const lines = ['# Đối chiếu spike E với D', '', `Model ${model}, effort medium. ${rows.length}/14 lượt đã chạy.`,
    '', '| Arm | Đúng / đã chạy | Input chưa cache + output / task đúng |',
    '|---|---:|---:|']
  for (const arm of ['OFF', 'CODE-ONLY']) {
    const group = rows.filter(row => row.arm === arm)
    const pass = group.filter(row => row.status === 'pass').length
    const cost = group.reduce((sum, row) => sum + (row.uncachedInput ?? 0) + (row.output ?? 0), 0)
    lines.push(`| ${arm} | ${pass}/${group.length} | ${pass ? Math.round(cost / pass) : '—'} |`)
  }
  lines.push('| D CODE-ONLY | 21/21 | 2089 |', '', 'Tổng token kể cả cache: ' + spent + '.',
    stop ? 'Dừng sớm: ' + stop : 'Đã chạy đủ bảy task trên mỗi arm.')
  writeFileSync(dir + '/REPORT.md', lines.join('\n') + '\n')
}

const poll = setInterval(() => { if (existsSync(kill)) controller.abort(new Error('CODE_MODE_KILL')) }, 100)
let runtime: AgentRuntime | undefined
let stop = ''
try {
  runtime = await createAgentRuntime({ providers: [provider] })
  for (const id of taskIds) {
    const task = fixture.tasks.find(task => task.id === id)
    assert.ok(task)
    for (const arm of ['OFF', 'CODE-ONLY']) {
      guard()
      if (ceiling - spent < 120_000) throw Error('Insufficient budget for another full attempt')
      const row = await attempt(runtime, task, arm)
      spent += row.total ?? 0
      rows.push(row)
      appendFileSync(dir + '/runs.jsonl', JSON.stringify(row) + '\n')
      console.log(row.task, arm, row.status, row.reason, row.total)
      if (row.status === 'infra-failed') throw Error(row.reason)
    }
  }
} catch (error) {
  stop = error instanceof Error ? error.message : String(error)
  console.error(stop)
  process.exitCode = 1
} finally {
  clearInterval(poll)
  await runtime?.close()
  summarize(stop)
}
