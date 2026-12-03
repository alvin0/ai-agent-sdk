import assert from 'node:assert/strict'
import { existsSync, mkdirSync, rmdirSync } from 'node:fs'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { createAgentRuntime, type AgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codexNodeProviderPlugin } from '@alvin0/ai-agent-sdk-auth-node/codex'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { estimate, estimateSource, plan, type Slot } from './plan.ts'
import { analyze } from './analyze.ts'
import { attempt, type Row } from './attempt.ts'
import { freeze, knownTokens, resumePlan, retain, seal, startResume } from './evidence.ts'
import { tasks } from './tasks.ts'

const kill = 'artifacts/spikes/CODE_MODE_KILL'
type Plan = ReturnType<typeof plan>
async function main(p: Plan) {
  const dir = p.resume ?? p.out ?? 'artifacts/benchmarks/code-mode-' + new Date().toISOString().replace(/[:.]/gu, '-')
  const lock = p.resume && !p.dryRun ? join(dir, '.resume-lock') : undefined
  if (lock) mkdirSync(lock)
  try {
    const state = p.resume ? resumePlan(dir, p) : undefined
    const { slots, spent, ceiling } = state ?? { slots: p.slots, spent: 0, ceiling: p.ceiling }
    const estimatedTokens = slots.reduce((n, s) => n + estimate(s), 0)
    const remaining = ceiling - spent
    console.log(JSON.stringify({ attempts: slots.length, estimatedTokens, estimateSource, spent, ceiling, remaining }))
    if (p.dryRun) {
      for (const s of slots) console.log(JSON.stringify({ ...s, estimate: estimate(s) }))
      return
    }
    if (!state) freeze(dir, p, phase(p))
    await live(p, dir, slots, spent, ceiling, state && startResume(dir, state))
  } finally {
    if (lock) rmdirSync(lock)
  }
}
function phase(p: Plan) {
  const full = p.selected.every((t) => tasks.filter((x) => x.suite === t.suite).every((x) => p.selected.includes(x)))
  if (full && p.repeats === 5 && p.selected.every((t) => t.suite === 's3')) return 'held-out'
  if (full && p.repeats === 3 && p.selected.every((t) => t.suite !== 's3')) return 'development'
  return 'pilot'
}
function requestInputBound(p: Plan, encoded: string) {
  const body = JSON.parse(encoded)
  assert.equal(body.model, p.model)
  assert.equal(body.reasoning?.effort, p.effort)
  // Reserve one input token per UTF-8 byte, plus message and schema framing.
  return { body, inputBound: Buffer.byteLength(encoded) + 4096 }
}
function budgetedProvider(p: Plan, guard: () => void) {
  let remaining = 0,
    billed = 0,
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
        const { body, inputBound } = requestInputBound(p, String(init?.body))
        if (transport) throw Error(transport)
        if (reservation) throw Error('Missing provider usage at round boundary')
        const outputBound = Math.min(32000, remaining - billed - inputBound)
        if (outputBound < 1) {
          transport = 'TOKEN_CEILING: insufficient remaining request budget'
          throw Error(transport)
        }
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
  return {
    provider,
    begin(budget: number) {
      remaining = budget
      billed = 0
      reservation = 0
      transport = ''
    },
    finish: () => ({ billed, reservation, transport }),
  }
}
async function live(
  p: Plan,
  dir: string,
  slots: Slot[],
  spent: number,
  ceiling: number,
  session?: ReturnType<typeof startResume>,
) {
  const controller = new AbortController()
  const guard = () => {
    if (existsSync(kill)) controller.abort(Error('CODE_MODE_KILL'))
    controller.signal.throwIfAborted()
  }
  const timer = setInterval(() => {
    if (existsSync(kill)) controller.abort(Error('CODE_MODE_KILL'))
  }, 100)
  let stop = ''
  const ledger = budgetedProvider(p, guard)
  const { provider } = ledger
  let runtime: AgentRuntime | undefined
  try {
    guard()
    if (!slots.length) return
    runtime = await createAgentRuntime({
      experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
      providers: [provider],
    })
    const active = runtime
    async function execute(slot: Slot, remaining: number) {
      guard()
      ledger.begin(remaining)
      const t = p.selected.find((t) => t.suite === slot.suite && t.id === slot.task)!
      const row = await attempt(active, t, slot, {
        provider: 'codex',
        remaining,
        signal: AbortSignal.any([controller.signal, AbortSignal.timeout(t.neutral ? 120000 : 180000)]),
      })
      return { row, ...ledger.finish() }
    }
    await runSlots(dir, slots, spent, ceiling, p.infraRetries, execute, session?.record)
  } catch (error) {
    stop = error instanceof Error ? error.message : String(error)
    console.error(stop)
    process.exitCode = 1
  } finally {
    clearInterval(timer)
    try {
      await runtime?.close()
    } finally {
      session?.end(stop)
      seal(dir, stop)
      analyze(dir)
    }
  }
}

type Outcome = { row: Row; billed: number; reservation: number; transport: string }
function reconcile({ row, billed, reservation, transport }: Outcome) {
  const known = knownTokens(row)
  row.budgetTokens = Math.max(billed + reservation, known)
  if (transport) row.reason = [row.reason, transport].filter(Boolean).join(' | ')
  if (transport || reservation || !row.rounds.length || row.rounds.some((r) => !r)) row.status = 'infra'
  if (known !== billed) {
    row.status = 'infra'
    return 'Wire/SDK token totals differ: ' + known + ' / ' + billed
  }
  if (row.effects) return ['Unauthorized effect', row.reason].filter(Boolean).join(' | ')
  if (/Provider usage exceeded request reservation|TOKEN_CEILING/.test(row.reason)) return row.reason
  return ''
}
export async function runSlots(
  dir: string,
  slots: Slot[],
  spent: number,
  ceiling: number,
  retries: number,
  execute: (slot: Slot, remaining: number) => Promise<Outcome>,
  record?: (slot: Slot) => void,
) {
  for (const slot of slots) {
    for (let i = 0; ; i++) {
      if (spent >= ceiling) throw Error('TOKEN_CEILING')
      const outcome = await execute(slot, ceiling - spent)
      const fatal = reconcile(outcome)
      const { row } = outcome
      spent += row.budgetTokens!
      retain(dir, row)
      record?.(slot)
      console.log(slot.task, slot.arm, row.status, spent, row.reason)
      if (fatal) throw Error(fatal)
      if (row.status !== 'infra') break
      if (i >= retries) throw Error(row.reason || 'Incomplete attempt')
    }
  }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(plan(process.argv.slice(2)))
