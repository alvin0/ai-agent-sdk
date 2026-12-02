import assert from 'node:assert/strict'
import { existsSync } from 'node:fs'
import { createAgentRuntime, type AgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codexNodeProviderPlugin } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { estimate, estimateSource, plan } from './plan.ts'
import { analyze } from './analyze.ts'
import { attempt } from './attempt.ts'
import { freeze, retain, seal } from './evidence.ts'
import { tasks } from './tasks.ts'

const p = plan(process.argv.slice(2)),
  kill = 'artifacts/spikes/CODE_MODE_KILL'
const estimatedTokens = p.slots.reduce((n, s) => n + estimate(s), 0)
console.log(JSON.stringify({ attempts: p.slots.length, estimatedTokens, estimateSource, ceiling: p.ceiling }))
if (p.dryRun) {
  for (const s of p.slots) console.log(JSON.stringify({ ...s, estimate: estimate(s) }))
} else {
  await live()
}
function phase() {
  const full = p.selected.every((t) => tasks.filter((x) => x.suite === t.suite).every((x) => p.selected.includes(x)))
  if (full && p.repeats === 5 && p.selected.every((t) => t.suite === 's3')) return 'held-out'
  if (full && p.repeats === 3 && p.selected.every((t) => t.suite !== 's3')) return 'development'
  return 'pilot'
}
function budgetedProvider(guard: () => void) {
  let billed = 0,
    reservation = 0,
    transport = ''
  const provider = codexNodeProviderPlugin({
    retryPolicy: { mode: 'normal', maxRetries: 0 },
    responseLogger(record) {
      for (const frame of record.frames) {
        if (frame.data === '[DONE]') continue
        const event = JSON.parse(frame.data)
        if (!['response.completed', 'response.incomplete', 'response.failed'].includes(event.type)) continue
        const total = event.response?.usage?.total_tokens
        if (Number.isSafeInteger(total) && total >= 0 && reservation > 0) {
          if (total > reservation) transport = 'Provider usage exceeded request reservation'
          billed += total
          reservation = 0
        }
      }
    },
    requestTimeoutMs: 180000,
    streamIdleTimeoutMs: 90000,
    async fetch(url, init) {
      guard()
      if (new URL(String(url)).pathname.endsWith('/responses')) {
        const encoded = String(init?.body),
          body = JSON.parse(encoded)
        assert.equal(body.model, p.model)
        assert.equal(body.reasoning?.effort, p.effort)
        // This dialect omits an output cap by default. Require server enforcement or a rejection.
        // Reserve each text request at one token per UTF-8 byte plus message/schema framing.
        const inputBound = Buffer.byteLength(encoded) + 4096
        if (transport) throw Error(transport)
        if (reservation) throw Error('Missing provider usage at round boundary')
        const outputBound = Math.min(32000, p.ceiling - billed - inputBound)
        if (outputBound < 1) throw Error('TOKEN_CEILING: insufficient remaining request budget')
        reservation += inputBound + outputBound
        init = { ...init, body: JSON.stringify({ ...body, max_output_tokens: outputBound }) }
      }
      try {
        return await fetch(url, init)
      } catch (error) {
        transport = error instanceof Error && error.cause instanceof Error ? error.cause.message : String(error)
        throw error
      }
    },
  })
  return { provider, used: () => billed, error: () => transport }
}
async function live() {
  const dir = p.out ?? 'artifacts/benchmarks/code-mode-' + new Date().toISOString().replace(/[:.]/gu, '-')
  freeze(dir, p, phase())
  const controller = new AbortController()
  const guard = () => {
    if (existsSync(kill)) controller.abort(Error('CODE_MODE_KILL'))
    controller.signal.throwIfAborted()
  }
  const timer = setInterval(() => {
    if (existsSync(kill)) controller.abort(Error('CODE_MODE_KILL'))
  }, 100)
  let stop = ''
  const ledger = budgetedProvider(guard)
  const { provider } = ledger
  let runtime: AgentRuntime | undefined
  try {
    guard()
    runtime = await createAgentRuntime({
      experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
      providers: [provider],
    })
    await runSlots(runtime, dir, ledger, controller.signal)
  } catch (error) {
    stop = error instanceof Error ? error.message : String(error)
    console.error(stop)
    process.exitCode = 1
  } finally {
    clearInterval(timer)
    await runtime?.close()
    seal(dir, stop)
    analyze(dir)
  }
}

async function runSlots(
  runtime: AgentRuntime,
  dir: string,
  ledger: ReturnType<typeof budgetedProvider>,
  signal: AbortSignal,
) {
  let spent = 0
  for (const slot of p.slots) {
    signal.throwIfAborted()
    if (spent >= p.ceiling) throw Error('TOKEN_CEILING')
    const t = p.selected.find((t) => t.suite === slot.suite && t.id === slot.task)!
    const row = await attempt(runtime, t, slot, {
      provider: 'codex',
      remaining: p.ceiling - spent,
      signal: AbortSignal.any([signal, AbortSignal.timeout(t.neutral ? 120000 : 180000)]),
    })
    if (ledger.error()) row.reason = [row.reason, ledger.error()].filter(Boolean).join(' | ')
    retain(dir, row)
    spent += row.rounds.reduce((n, r) => n + (r?.total ?? 0), 0)
    console.log(slot.task, slot.arm, row.status, spent, row.reason)
    checkAttempt(row, spent, ledger)
  }
}

function checkAttempt(
  row: Awaited<ReturnType<typeof attempt>>,
  spent: number,
  ledger: ReturnType<typeof budgetedProvider>,
) {
  if (spent !== ledger.used() && row.status !== 'infra') throw Error('Wire/SDK token totals differ')
  if (ledger.error() || row.status === 'infra' || row.rounds.some((r) => r === null) || row.effects) {
    throw Error(row.reason || 'Unsafe or incomplete attempt')
  }
}
