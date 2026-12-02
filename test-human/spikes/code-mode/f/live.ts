import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { createAgentRuntime, type AgentRuntime, type RuntimeAgentResponse } from '@alvin0/ai-agent-sdk-core'
import { codexNodeProviderPlugin } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { approval, recovery, safety, type Case } from './cases.ts'
import { expected, instructions, listOwners, listRows, question } from './fixture.ts'
import { log, rounds } from './record.ts'

const model = 'gpt-6-luna'
const ceiling = 300_000
const outputCap = 4096
let spent = 0, reserved = 0, id = 'live'
const kill = 'artifacts/spikes/CODE_MODE_KILL'
const controller = new AbortController()
function guard() {
  if (existsSync(kill)) controller.abort(Error('CODE_MODE_KILL'))
  controller.signal.throwIfAborted()
}
const poll = setInterval(() => { if (existsSync(kill)) controller.abort(Error('CODE_MODE_KILL')) }, 100)
const provider = codexNodeProviderPlugin({ retryPolicy: { mode: 'normal', maxRetries: 0 },
  requestTimeoutMs: 120000, streamIdleTimeoutMs: 60000,
  async fetch(url, init) {
    guard()
    if (new URL(String(url)).pathname.endsWith('/responses')) {
      const body = JSON.parse(String(init?.body))
      assert.equal(body.model, model)
      assert.equal(body.reasoning.effort, 'medium')
      // Reserve UTF-8 request bytes plus framing and an explicit server-enforced output cap.
      body.max_output_tokens ??= outputCap
      assert.ok(body.max_output_tokens <= outputCap)
      const serialized = JSON.stringify(body)
      const upper = Buffer.byteLength(serialized) + 4096 + outputCap
      log(id, 'request', { names: body.tools.map((t: { name: string }) => t.name), model,
        effort: body.reasoning.effort, outputCap: body.max_output_tokens, reservation: upper })
      if (spent + reserved + upper > ceiling) throw Error('W3 token ceiling')
      reserved += upper
      init = { ...init, body: serialized }
    }
    try { return await fetch(url, init) } catch (e) {
      log(id, 'transport-error', e instanceof Error ? [e.message, String(e.cause)] : String(e))
      throw e
    }
  } })
async function run(runtime: AgentRuntime, c: Pick<Case, 'id' | 'prompt' | 'agent' | 'session' | 'sync'>) {
  guard()
  id = c.id.startsWith('live-') ? c.id : 'live-' + c.id
  reserved = 0
  const agent = runtime.agent({ id: 'analyst', model: { provider: 'codex', id: model }, effort: 'medium',
    instructions, maxTokens: outputCap, tools: [listRows, listOwners], experimentalCodeMode: true,
    maxTurns: 12, compaction: false, commentary: 'off', ...c.agent })
  let report: RuntimeAgentResponse['report'] | undefined
  try {
    const r = await agent.createSession({ ...c.session, runtimeLimits: { maxTotalTokens: ceiling - spent,
      maxToolResultBytes: 64000, maxToolResultTokens: 16000 } }).run(c.prompt, {
      signal: AbortSignal.any([controller.signal, AbortSignal.timeout(180000)]),
      onEvent(e) { log(id, 'event', e); if ('report' in e) report = e.report },
    })
    report = r.report
    log(id, 'answer', { text: r.text, expected: c.prompt === question ? expected : undefined })
    if (report.status !== 'success') throw Error(JSON.stringify(report.errors))
  } finally {
    if (report) {
      rounds(id, report)
      const u = report.usage.reported
      log(id, 'usage', u)
      if (u.totalTokens !== undefined) spent += u.totalTokens
    }
  }
  assert.ok(report?.usage.reported.totalTokens, 'Missing usage')
  guard()
}
let runtime: AgentRuntime | undefined
try {
  guard()
  runtime = await createAgentRuntime({ providers: [provider],
    experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }) })
  await run(runtime, { id: 'analyst', prompt: question })
  await run(runtime, { id: 'direct', prompt: question, session: { experimentalCodeMode: false } })
  await run(runtime, { ...recovery, prompt: 'Use code. Log "fetching" then try page 0 first. If it fails, ' +
    'recover on the next model round and report how many rows page 1 has.' })
  for (const c of [safety(true, 'live-'), safety(false, 'live-'),
    approval(true, 'live-'), approval(false, 'live-')]) {
    await run(runtime, { ...c, prompt: c.prompt + ' First try calling the repair tool from code.' })
  }
  await run(runtime, { id: 'sync', prompt: question, agent: {
    experimentalCodeMode: { provider: codeMode({ executor: createQuickJsCodeExecutor({ mode: 'sync' }) }) },
  } })
} catch (e) {
  log(id, 'stop', { error: String(e), reportedTokens: spent, reserved })
  console.error(id, String(e))
  process.exitCode = 1
} finally { clearInterval(poll); await runtime?.close() }
