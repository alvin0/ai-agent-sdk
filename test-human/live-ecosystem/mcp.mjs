import assert from 'node:assert/strict'
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { setTimeout } from 'node:timers/promises'
import { connectMcpStdio } from '@alvin0/ai-agent-sdk-mcp-node'
import { collect, createCodexRuntime, model, recordFailure, runtimeLimits } from './codex.mjs'

const scratch = await mkdtemp(join(tmpdir(), 'sdk-live-mcp-'))
const audit = join(scratch, 'server.jsonl')
const server = fileURLToPath(new URL('./mcp-server.mjs', import.meta.url))
const receipts = async () => (await readFile(audit, 'utf8')).trim().split('\n').filter(Boolean).map(line => JSON.parse(line))
async function waitFor(tool, signal) {
  while (!(await receipts()).some(row => row.tool === tool)) await setTimeout(50, undefined, { signal })
}

let runtime, connection, phase = 'connection'
try {
  await writeFile(audit, '')
  connection = await connectMcpStdio({
    serverName: 'warehouse', command: process.execPath, args: [server, audit],
    env: { PATH: process.env.PATH ?? '' }, reconnect: false, operationTimeoutMs: 7_500, toolCallTimeoutMs: 10_000,
  })
  runtime = await createCodexRuntime()
  const agent = runtime.agent({
    id: 'warehouse-check', compaction: false, toolSources: [connection],
    instructions: 'Use the named tools in the requested order. Repeat worker receipts exactly.',
  })

  phase = 'cancellation'
  const controller = new AbortController()
  const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(25_000)])
  const canceled = agent.createSession({ runtimeLimits })
  const pending = collect(canceled.stream('Call hold_order now with probe cancel-probe.', { signal }))
  try {
    await Promise.race([
      waitFor('hold_order', signal),
      pending.then(outcome => { throw outcome.error ?? new Error('Run completed before entering hold_order') }),
    ])
  } finally {
    controller.abort(new Error('Fixture requested cancellation'))
  }
  const cancellation = await pending
  assert.ok(cancellation.error)
  assert.equal(canceled.isRunning, false)
  assert.equal(connection.state.status, 'ready')
  await waitFor('hold_canceled', AbortSignal.timeout(2_000))

  phase = 'same-connection-recovery'
  const recovery = await collect(agent.createSession({ runtimeLimits }).stream(
    'Call price_order for sku test-dock and quantity 3. Then call attest_order with that exact receipt and quoteTotal. Return the final total and exact attestation.',
    { signal: AbortSignal.timeout(45_000) },
  ))
  if (recovery.error) throw recovery.error
  const log = await receipts()
  assert.deepEqual(log.map(row => row.tool), ['hold_order', 'hold_canceled', 'price_order', 'attest_order'])
  const [, , quote, attestation] = log
  assert.equal(quote.receipt, attestation.receipt)
  assert.equal(attestation.finalTotal, 404)
  assert.equal(recovery.result.completed, true)
  assert.match(recovery.result.text, /\b404\b/)
  assert.ok(recovery.result.text.includes(attestation.attestation))
  assert.deepEqual(recovery.completedTools, ['mcp__warehouse__price_order', 'mcp__warehouse__attest_order'])
  assert.ok(recovery.deltas > 0 && recovery.result.report.modelCalls.length >= 3)
  console.log(JSON.stringify({ status: 'passed', model, transport: 'stdio', serverAborted: true,
    cancelCode: cancellation.error.code, sameConnectionRecovered: true, modelCalls: recovery.result.report.modelCalls.length,
    deltas: recovery.deltas, completedTools: recovery.completedTools, finalTotal: 404, attestationVerified: true }))
} catch (error) {
  recordFailure(phase, error)
} finally {
  await runtime?.close()
  await connection?.closeWithReport()
  await rm(scratch, { recursive: true, force: true })
}
