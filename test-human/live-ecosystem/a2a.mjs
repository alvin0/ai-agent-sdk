import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { createServer } from 'node:http'
import { fileURLToPath } from 'node:url'
import { linkA2AAgent } from '@alvin0/ai-agent-sdk-a2a/client'
import {
  createAgentCardFromDefinition, createDefinedAgentA2AServer, JsonRpcTransportHandler, ServerCallContext,
} from '@alvin0/ai-agent-sdk-a2a/server'
import { ModelAdapter, ModelRegistry, ReasoningEffortId } from '@alvin0/ai-agent-sdk-core'
import { defineAgent } from '@alvin0/ai-agent-sdk-core/agent'
import { confiningPolicy, resolveSandboxPolicy } from '@alvin0/ai-agent-sdk-sandbox'
import { localSandbox, sandboxSpawnOptions } from '@alvin0/ai-agent-sdk-sandbox-node'
import { collect, createCodexRuntime, model, recordFailure, runtimeLimits } from './codex.mjs'

const useSandbox = !process.argv.includes('--no-sandbox')
const receipt = randomUUID()
const total = 12 * 115 - 60
const reply = `${total} ${receipt}`
const requests = [], frames = []
let runtime, linked, a2a, transport, sandboxEvidence, workerCalls = 0, phase = 'sandbox'
let printReply = () => reply

class InvoiceWorker extends ModelAdapter {
  async * stream(options) {
    const input = options.messages.at(-1).content.filter(block => block.type === 'text').map(block => block.text).join(' ')
    for (const amount of [12, 115, 60]) assert.match(input, new RegExp(`\\b${amount}\\b`))
    workerCalls++
    const text = printReply()
    yield { type: 'text-delta', index: 0, text }
    yield { type: 'block-end', index: 0, block: { type: 'text', text } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }

  async resolveModel(provider, model) {
    const effort = ReasoningEffortId('medium')
    return { provider, id: model, name: model, reasoning: { efforts: [{ id: effort, name: 'medium' }], defaultEffort: effort } }
  }
}

const server = createServer(async (request, response) => {
  try {
    if (request.method === 'GET' && request.url === '/.well-known/agent-card.json') {
      requests.push('discovery')
      response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(a2a.agentCard))
      return
    }
    if (request.method !== 'POST' || request.url !== '/a2a') {
      response.writeHead(404).end()
      return
    }
    let body = ''
    for await (const chunk of request) {
      body += chunk
      if (body.length > 16_384) { response.writeHead(413).end(); return }
    }
    const version = request.headers['a2a-version']
    assert.equal(version, a2a.agentCard.supportedInterfaces[0].protocolVersion)
    const message = JSON.parse(body)
    requests.push(message.method)
    const result = await transport.handle(message, new ServerCallContext({ requestedVersion: version }))
    if (result[Symbol.asyncIterator]) {
      response.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' })
      for await (const frame of result) response.write('data: ' + JSON.stringify(frame) + '\n\n')
      response.end()
    } else {
      response.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(result))
    }
  } catch {
    if (!response.headersSent) response.writeHead(500)
    response.end()
  }
})

try {
  if (useSandbox) {
    const cwd = fileURLToPath(new URL('.', import.meta.url))
    const sandbox = localSandbox({ requireEnforcement: 'full' })
    const policy = confiningPolicy(resolveSandboxPolicy({ cwd }, { workspaceRoot: cwd, mode: 'read-only', network: 'deny' }))
    assert.equal(await sandbox.fence(policy).isWritable(fileURLToPath(new URL('./denied.txt', import.meta.url))), false)
    const command = [process.execPath, '-e', 'process.stdout.write(process.argv[1])', reply]
    const confined = await sandbox.confine(command, policy)
    assert.equal(confined.networkEnforcement, 'full')
    printReply = () => {
      const child = spawnSync(confined.argv[0], confined.argv.slice(1), {
        ...sandboxSpawnOptions(confined, { detached: false }), cwd, encoding: 'utf8', timeout: 3_000,
      })
      assert.equal(child.status, 0)
      assert.equal(child.stdout, reply)
      sandboxEvidence = { backend: confined.backend, enforcement: confined.enforcement,
        networkEnforcement: confined.networkEnforcement, childStatus: child.status, readOnlyFenceDeniedWrite: true }
      return child.stdout
    }
  }

  phase = 'discovery'
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const baseUrl = `http://127.0.0.1:${server.address().port}`
  const worker = defineAgent({ id: 'invoice-worker', provider: 'fixture', model: 'fixture', instructions: 'Calculate the synthetic invoice.' })
  const registry = new ModelRegistry()
  registry.registerAdapter(['fixture'], new InvoiceWorker())
  const card = createAgentCardFromDefinition(worker, { url: baseUrl + '/a2a', protocolBinding: 'JSONRPC' })
  a2a = createDefinedAgentA2AServer({ agent: worker, registry, agentCard: card, taskTimeoutMs: 8_000, maxRunningTasks: 2 })
  transport = new JsonRpcTransportHandler(a2a.requestHandler)
  runtime = await createCodexRuntime()
  const lead = runtime.agent({
    id: 'invoice-lead', instructions: 'Delegate the calculation through followup_task. Copy the exact receipt from the peer.',
    compaction: false,
  })
  const team = runtime.team({ id: 'live-invoice', operationTimeoutMs: 12_000,
    members: [{ name: 'lead', agent: lead, role: 'lead', session: { runtimeLimits } }] })
  linked = await linkA2AAgent(team, {
    name: 'receipt_worker', baseUrl, allowedOrigins: [baseUrl], requireHttps: false, allowPrivateNetwork: true,
    streaming: true, timeoutMs: 10_000, onStreamEvent: frame => { frames.push(frame.payload?.$case) },
  })

  phase = 'delegation'
  const response = await collect(team.session('lead').stream(
    'Use followup_task to delegate to receipt_worker. Ask for the invoice for 12 units at 115 cents each, minus a 60 cent rebate. Return the amount in cents and the exact worker receipt.',
    { signal: AbortSignal.timeout(45_000) },
  ))
  if (response.error) throw response.error
  assert.equal(response.result.completed, true)
  assert.match(response.result.text, /\b(?:1320|1,320)\b/)
  assert.ok(response.result.text.includes(receipt))
  assert.equal(workerCalls, 1)
  assert.ok(requests.includes('discovery') && requests.includes('SendStreamingMessage'))
  assert.ok(frames.length > 0 && response.completedTools.includes('followup_task'))
  assert.ok(response.deltas > 0 && response.result.report.modelCalls.length >= 2)
  if (useSandbox) assert.ok(sandboxEvidence)
  console.log(JSON.stringify({ status: 'passed', model, transport: 'loopback JSON-RPC 1.0/SSE',
    requests, frames, workerCalls, modelCalls: response.result.report.modelCalls.length, deltas: response.deltas,
    completedTools: response.completedTools, total, receiptVerified: true, sandbox: sandboxEvidence ?? 'disabled' }))
} catch (error) {
  recordFailure(phase, error)
} finally {
  await runtime?.close()
  const unlink = linked?.unlinkWithReport()
  const dispose = await a2a?.executor.disposeWithReport()
  if (server.listening) {
    const closed = once(server, 'close')
    server.close()
    server.closeAllConnections()
    await closed
  }
  if (unlink?.status === 'failed' || (dispose && dispose.status !== 'disposed')) {
    recordFailure('cleanup', new Error('A2A cleanup failed'))
  }
}
