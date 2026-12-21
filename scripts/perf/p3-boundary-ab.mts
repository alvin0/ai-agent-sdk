// Run after building the Rust and workspace artifacts.
// node scripts/perf/p3-boundary-ab.mts [--iterations=25] [--workloads=REGEXP] [--profile]
// Compare complete operations at each scale. p10/p90 show per-operation spread.
import assert from 'node:assert/strict'
import { beginSample, endSample, runLanes, steadyProfile } from './p2-wire-ab.mts'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { mkdtemp, rm } from 'node:fs/promises'
import { createRequire, findPackageJSON, registerHooks } from 'node:module'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { isDeepStrictEqual } from 'node:util'
import { Worker } from 'node:worker_threads'
import { deserialize, serialize } from 'node:v8'
import { runtimePackages, nativePlatform, workspace } from '../rust-build/common.mts'
import { diagnose, installHostProbes, instrumentBinding } from './diagnose-probes.mts'
import type { DecisionRequest } from '@alvin0/ai-agent-sdk-decision-adapter'
import type { Client as A2AClient } from '@a2a-js/sdk/client'
import type { Message, StreamResponse } from '@a2a-js/sdk'
import type { CodeModeRequest } from '@alvin0/ai-agent-sdk-code-mode'
import type { SpanId, TraceId } from '@alvin0/ai-agent-sdk-core'

type Backend = 'baseline' | 'native' | 'wasm'
type Sample = { elapsed: number; output: unknown }
type RecordPhase = <T>(label: string, run: () => Promise<T>) => Promise<T>
type Case = { name: string; distinct?: true; prepare?: () => Promise<void>; finish?: () => Promise<void>; run: (record?: RecordPhase) => Promise<Sample>; phased?: true }
type Spread = { medianMs: number; p10Ms: number; p90Ms: number }
type Result = { peer?: Spread; sdk?: Spread; name: string; output: unknown; medianMs: number; p10Ms: number; p90Ms: number; opsPerSecond: number }

const baseline = '/tmp/sdk-baseline-65bdc1d'
const outputDir = resolve(workspace, 'target/perf')
const backends: Backend[] = ['baseline', 'native', 'wasm']
const [mode, selected, workerCount, workerPattern] = process.argv.slice(2)

function entry(root: string, slug: string, file = 'index'): string {
  const manifest = JSON.parse(readFileSync(resolve(root, 'packages', slug, 'package.json'), 'utf8')) as {
    exports: Record<string, string | { types?: string }>
  }
  const exported = manifest.exports[file === 'index' ? '.' : './' + file]
  assert(typeof exported === 'object' && typeof exported.types === 'string', `Missing entry ${slug}/${file}`)
  return pathToFileURL(resolve(root, 'packages', slug, exported.types.replace(/\.d\.(m?)ts$/, '.$1js'))).href
}

async function selectBackend(backend: Backend, trace = false) {
  const root = backend === 'baseline' ? baseline : workspace
  // A companion can import Core by its package name. Resolve it to the same
  // build as the direct imports, bypassing automatic backend selection.
  const prefix = '@alvin0/ai-agent-sdk-'
  registerHooks({
    resolve(specifier, context, next) {
      if (!specifier.startsWith(prefix)) return next(specifier, context)
      const [slug, ...subpath] = specifier.slice(prefix.length).split('/')
      const file = subpath.join('/') || 'index'
      if (!slug || file === 'package.json') return next(specifier, context)
      return { shortCircuit: true, url: entry(root, slug, file) }
    },
  })
  if (backend !== 'baseline') {
    const addon = backend === 'native'
      ? createRequire(import.meta.url)(resolve(workspace, 'rust/npm', nativePlatform().suffix, 'sdk.node'))
      : undefined
    for (const { root: packageRoot, nodeOnly, wasmStage, slug } of runtimePackages) {
      const loader = await import(pathToFileURL(resolve(packageRoot, 'dist/internal/rust-runtime/index.' + (nodeOnly ? 'mjs' : 'js'))).href)
      const binding = addon ?? await import(pathToFileURL(resolve(wasmStage, 'sdk.js')).href)
      if (!addon) binding.initSync({ module: readFileSync(resolve(wasmStage, 'sdk_bg.wasm')) })
      const encoderURL = new URL('../rust-build/loaders/node-context-utf16.mjs', import.meta.url)
      const encoder = backend === 'native' && slug === 'core'
        ? (await import(encoderURL.href)).encodeContextUtf16
        : undefined
      loader.installRustRuntime(backend, trace ? instrumentBinding(binding) : binding, undefined, encoder)
      assert.equal(loader.rustRuntimeBackend(), backend)
    }
  }
  return (slug: string, file?: string) => import(entry(root, slug, file))
}

function syncCalls(name: string, count: number, call: (index: number) => unknown): Case {
  return { name, async run() {
    const output = new Array<unknown>(count)
    const start = performance.now()
    for (let index = 0; index < count; index++) output[index] = call(index)
    return { elapsed: performance.now() - start, output }
  } }
}

function distinctCalls(name: string, count: number, prepare: (revision: string) => () => unknown): Case {
  let sequence = 0
  return { name, distinct: true, async run() {
    const calls = Array.from({ length: count }, () => prepare(String(++sequence).padStart(8, '0')))
    return syncCalls(name, count, index => calls[index]!()).run()
  } }
}

function asyncCalls(name: string, count: number, call: (index: number) => Promise<unknown>): Case {
  return { name, async run() {
    const output = new Array<unknown>(count)
    const start = performance.now()
    for (let index = 0; index < count; index++) output[index] = await call(index)
    return { elapsed: performance.now() - start, output }
  } }
}

function makeResponses(size: number, Role: typeof import('@a2a-js/sdk').Role,
  TaskState: typeof import('@a2a-js/sdk').TaskState) {
  const message: Message = {
    messageId: 'scripted-reply', contextId: 'scripted-context', taskId: '', role: Role.ROLE_AGENT,
    parts: Array.from({ length: size }, (_, index) => ({
      content: { $case: 'text', value: 'Result fragment ' + index },
      mediaType: 'text/plain', filename: '', metadata: undefined,
    })),
    metadata: undefined, extensions: [], referenceTaskIds: [],
  }
  const events: StreamResponse[] = [
    ...message.parts.slice(0, -1).map((_part, index): StreamResponse => ({
      payload: { $case: 'task', value: {
        id: 'scripted-task', contextId: 'scripted-context',
        status: { state: TaskState.TASK_STATE_WORKING, message: undefined, timestamp: undefined },
        artifacts: [], history: [], metadata: { index },
      } },
    })),
    { payload: { $case: 'message', value: message } },
  ]
  return { message, events }
}

async function* workloads(load: Awaited<ReturnType<typeof selectBackend>>, pattern: RegExp): AsyncGenerator<Case> {
  const sandbox = await load('sandbox') as typeof import('@alvin0/ai-agent-sdk-sandbox')
  const decision = await load('decision-adapter') as typeof import('@alvin0/ai-agent-sdk-decision-adapter')
  const adapter = new class extends decision.DecisionAdapter {
    override async evaluate(request: DecisionRequest) {
      return { model: request.model, answers: {} }
    }
  }()
  const prepared = await adapter.prepareDecisionCall('scripted', 'gpt-6-luna')
  const decisionRequest: DecisionRequest = { provider: 'scripted', model: 'gpt-6-luna', state: 'Process the scripted record', questions: {} }
  for (const size of [128, 4096]) {
    yield syncCalls('micro-mode/' + size, size, index =>
      sandbox.isSandboxMode(index % 2 === 0 ? 'read-only' : undefined))
    const defaults = { mode: 'workspace-write', workspaceRoot: '/workspace' } as const
    const requests = [{ mode: 'read-only' }, { network: 'deny' }] as const
    yield syncCalls('micro-policy/' + size, size, index =>
      sandbox.resolveSandboxPolicy(requests[index % requests.length]!, defaults))
    yield distinctCalls('micro-policy-cold/' + size, size, revision => {
      const deployment = { ...defaults, workspaceRoot: '/workspace/' + revision }
      const input = { ...requests[Number(revision) % requests.length]! }
      return () => sandbox.resolveSandboxPolicy(input, deployment)
    })
    yield asyncCalls('micro-callback/' + size, size, () => prepared.evaluate(decisionRequest))
    yield asyncCalls('micro-promise/' + size, size, () => adapter.listModels('scripted'))
  }
  for (const size of [8, 256]) {
    const defaults = { mode: 'workspace-write', workspaceRoot: '/workspace', network: 'allow-all' } as const
    const entries = Array.from({ length: size }, (_, index) => ({
      path: '/workspace/project-' + index,
      access: index % 2 === 0 ? 'deny' as const : 'read' as const,
    }))
    yield syncCalls('sandbox-policy/' + size, 32, index =>
      sandbox.resolveSandboxPolicy({ cwd: '/workspace/session-' + index, entries, network: 'deny' }, defaults))
    yield distinctCalls('sandbox-policy-cold/' + size, 32, revision => {
      const input = { cwd: '/workspace/session-' + revision, network: 'deny' as const,
        entries: entries.map(entry => ({ ...entry, path: entry.path + '-' + revision })) }
      const deployment = { ...defaults }
      return () => sandbox.resolveSandboxPolicy(input, deployment)
    })
  }

  const { InMemoryTransport } = await import('@modelcontextprotocol/client')
  const { McpClientConnection } = await load('mcp', 'client') as typeof import('@alvin0/ai-agent-sdk-mcp/client')
  const { createSdkMcpServer } = await load('mcp', 'server') as typeof import('@alvin0/ai-agent-sdk-mcp/server')
  const { ToolRegistry, defineTool } = await load('core', 'tools') as typeof import('@alvin0/ai-agent-sdk-core/tools')
  for (const size of [12, 160]) {
    async function open(revision: string) {
      const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair()
      const tools = new ToolRegistry()
      for (let index = 0; index < size; index++) {
        tools.register(defineTool({
          name: 'lookup_' + index, description: 'Look up a scripted record.' + revision,
          parameters: { type: 'object', properties: { key: { type: 'number', ...(revision && { description: revision }) } }, required: ['key'] },
          execute: () => ({ value: index, ...(revision && { revision }) }),
        }))
      }
      const server = createSdkMcpServer({ name: 'fixture', version: '1.0.0', tools })
      await server.connect(serverTransport)
      const connection = new McpClientConnection({ serverName: 'fixture', reconnect: false }, () => clientTransport)
      await connection.connect()
      return { connection, async close() {
        await connection.close()
        await server.close()
      } }
    }
    for (const cold of [false, true]) {
      const name = (cold ? 'mcp-catalog-calls-cold/' : 'mcp-catalog-calls/') + size
      if (!pattern.test(name)) continue
      const shared = cold ? undefined : await open('')
      let sequence = 0
      let current = shared
      try {
        yield { name, ...(cold ? { distinct: true as const } : { phased: true as const }),
          async prepare() {
            if (!shared) current = await open(String(++sequence).padStart(6, '0'))
          },
          async finish() {
            if (!shared) await current?.close()
          },
          async run(record?: RecordPhase) {
            const { connection } = current!
            const before = connection.state.catalogRevision
            const start = performance.now()
            if (record === undefined) await connection.refreshTools()
            else await record('refresh', () => connection.refreshTools())
            const names = connection.tools.names()
            const call = () => connection.withClient(async client => {
              const replies = []
              for (let index = 0; index < size; index += 4) {
                replies.push(await client.callTool({ name: 'lookup_' + index, arguments: { key: index } }))
              }
              return replies
            })
            const replies = record === undefined ? await call() : await record('calls', call)
            const elapsed = performance.now() - start
            const revisionChange = connection.state.catalogRevision - before
            assert.equal(revisionChange, 1)
            assert.equal(names.length, size)
            return { elapsed, output: { names, replies, revisionChange } }
          },
        }
      } finally {
        await shared?.close()
      }
    }
  }

  const { Role, TaskState } = await import('@a2a-js/sdk')
  const { createA2AAgentLink } = await load('a2a', 'client') as typeof import('@alvin0/ai-agent-sdk-a2a/client')
  for (const size of [4, 96]) {
    if (!['request', 'stream'].some(kind => pattern.test(`a2a-${kind}/${size}`))) continue
    const { message, events } = makeResponses(size, Role, TaskState)
    const request = {
      teamId: 'fixture-team', sender: 'lead', senderAgentId: 'lead', messageId: 'scripted-request',
      content: [{ type: 'text' as const, text: 'Fetch the scripted results' }],
    }
    for (const streaming of [false, true]) {
      const name = `a2a-${streaming ? 'stream' : 'request'}/${size}`
      if (!pattern.test(name)) continue
      const client = {
        async sendMessage() { return structuredClone(message) },
        async *sendMessageStream() { for (const event of events) yield structuredClone(event) },
      } as unknown as A2AClient
      let observed: StreamResponse[] = []
      const link = await createA2AAgentLink({
        agentId: 'scripted', client, streaming, maxStreamEvents: 128,
        onStreamEvent: event => { observed.push(event) },
      })
      yield asyncCalls(name, 8, async () => {
        observed = []
        const reply = await link.send(request)
        return { reply, observed }
      })
    }
  }

  const { JsonlObservationJournalExporter } = await load('observability-node') as typeof import('@alvin0/ai-agent-sdk-observability-node')
  const signal = new AbortController().signal
  const time = '2026-01-01T00:00:00.000Z'
  for (const size of [16, 256]) {
    yield { name: 'journal-write/' + size, phased: true, async run(record?: RecordPhase) {
      const rootDir = await mkdtemp(resolve(outputDir, 'p3-journal-'))
      let nextSegment = 0
      const journal = new JsonlObservationJournalExporter({
        rootDir, mode: 'operational', now: () => new Date(time),
        segmentId: () => 'p3boundary' + ++nextSegment,
      })
      const batches = Array.from({ length: 4 }, (_, batch) => ({
        schemaVersion: 1 as const, batchId: 'batch-' + batch, createdAt: time,
        events: Array.from({ length: size }, (_, index) => {
          const sequence = batch * size + index + 1
          return {
            schemaVersion: 1 as const, eventId: sequence.toString(16).padStart(32, '0'), sequence, name: 'sdk.model.call' as const,
            phase: 'point' as const, occurredAt: time, monotonicMs: sequence, priority: 'normal' as const,
            resource: { sdkName: 'ai-agent-sdk' as const, sdkVersion: 'benchmark', runtime: 'node' as const },
            correlation: {
              traceId: 'a'.repeat(32) as TraceId,
              spanId: sequence.toString(16).padStart(16, '0') as SpanId,
              parentSpanId: null, runId: 'scripted-run',
            },
            data: { text: 'Processed scripted record ' + sequence, inputTokens: 42 },
          }
        }),
      }))
      try {
        await journal.ready()
        const start = performance.now()
        const write = async () => {
          const receipts = []
          for (const batch of batches) receipts.push(await journal.export(batch, signal))
          return receipts
        }
        const receipts = record === undefined ? await write() : await record('export', write)
        const elapsed = performance.now() - start
        const recovered = record === undefined ? await journal.recover() : await record('recover', () => journal.recover())
        const records = recovered.records.map(({ event, payloadJson }) => ({ event, payloadJson }))
        assert.equal(records.length, 4 * size)
        assert.equal(recovered.quarantinedSegments.length, 0)
        assert.equal(recovered.truncatedSegments.length, 0)
        assert(receipts.every(receipt => receipt.accepted))
        return { elapsed, output: { receipts, records } }
      } finally {
        await journal.shutdown(signal)
        await rm(rootDir, { recursive: true, force: true })
      }
    } }
  }

  const { createQuickJsCodeExecutor } = await load('code-mode-quickjs') as typeof import('@alvin0/ai-agent-sdk-code-mode-quickjs')
  const { DEFAULT_CODE_MODE_LIMITS } = await load('code-mode') as typeof import('@alvin0/ai-agent-sdk-code-mode')
  for (const size of [2, 32]) {
    const executor = createQuickJsCodeExecutor()
    const request: CodeModeRequest = {
      code: `let sum = 0; for (let index = 0; index < ${size}; index++) {
        const reply = await callTool('lookup', { index }); sum += reply.index;
      } return sum;`,
      catalog: [{ name: 'lookup', description: 'Look up a scripted record', parameters: { type: 'object' }, output: 'unknown' }],
      limits: DEFAULT_CODE_MODE_LIMITS, signal,
    }
    yield asyncCalls('quickjs-program/' + size, 1, async () => {
      const calls: unknown[] = []
      const reply = await executor.execute(request, {
        async call(tool, args) {
          calls.push({ tool, args })
          return { ok: true, value: args, schema: 'unchecked' }
        },
        load: () => ({ ok: false, code: 'GONE', message: 'not retained' }),
      })
      assert.equal(reply.result, size * (size - 1) / 2)
      assert.equal(calls.length, size)
      return { reply, calls }
    })
  }
}

async function diagnoseWorker(backend: Backend, pattern: RegExp) {
  const restore = installHostProbes()
  try {
    const load = await selectBackend(backend, true)
    type Metrics = Omit<Awaited<ReturnType<typeof diagnose>>, 'output'>
    const rows: Record<string, Metrics & { phases?: Record<string, Metrics> }> = {}
    for await (const workload of workloads(load, pattern)) {
      if (!pattern.test(workload.name)) continue
      await workload.prepare?.()
      if (/^(?:micro-policy|sandbox-policy)\//.test(workload.name)) await workload.run()
      const { output: expected, ...metrics } = await diagnose(() => workload.run())
      await workload.finish?.()
      if (!workload.phased) {
        rows[workload.name] = metrics
        continue
      }
      const phases: Record<string, Metrics> = {}
      const record: RecordPhase = async (label, run) => {
        const { output, ...metrics } = await diagnose(run)
        phases[label] = metrics
        return output as Awaited<ReturnType<typeof run>>
      }
      const measured = await workload.run(record)
      assert.deepEqual(measured.output, (expected as Sample).output, workload.name + ' phase trace parity')
      rows[workload.name] = { ...metrics, phases }
    }
    assert(Object.keys(rows).length > 0, `No workloads match ${pattern}`)
    console.log(JSON.stringify(rows))
  } finally {
    restore()
  }
}


function spread(times: number[]): Spread {
  times.sort((left, right) => left - right)
  const percentile = (fraction: number) => {
    const position = (times.length - 1) * fraction
    const lower = Math.floor(position)
    return times[lower]! + (times[Math.ceil(position)]! - times[lower]!) * (position - lower)
  }
  return { medianMs: percentile(0.5), p10Ms: percentile(0.1), p90Ms: percentile(0.9) }
}

async function peerCase(name: string): Promise<Case | undefined> {
  const size = Number(name.split('/')[1])
  if (name.startsWith('a2a-')) {
    const { Role, TaskState } = await import('@a2a-js/sdk')
    const { message, events } = makeResponses(size, Role, TaskState)
    async function* stream() { for (const event of events) yield structuredClone(event) }
    if (name.startsWith('a2a-request/')) return asyncCalls(name, 8, async () => structuredClone(message))
    return asyncCalls(name, 8, async () => {
      const observed = []
      for await (const event of stream()) observed.push(event)
      return observed
    })
  }
  if (!name.startsWith('mcp-')) return
  const { Client, InMemoryTransport } = await import('@modelcontextprotocol/client')
  const { Server } = await import('@modelcontextprotocol/server')
  const cold = name.includes('-cold/')
  let sequence = 0
  async function open(revision: string) {
    const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair()
    const client = new Client({ name: 'client', version: '1.0.0' })
    const server = new Server({ name: 'fixture', version: '1.0.0' }, { capabilities: { tools: {} } })
    const tools = Array.from({ length: size }, (_, index) => ({
      name: 'lookup_' + index, description: 'Look up a scripted record.' + revision,
      inputSchema: { type: 'object' as const, properties: { key: { type: 'number', ...(revision && { description: revision }) } }, required: ['key'] },
    }))
    const responses = tools.map((_, value) => {
      const structuredContent = { value, ...(revision && { revision }) }
      return { content: [{ type: 'text' as const, text: JSON.stringify(structuredContent, null, 2) }], structuredContent }
    })
    server.setRequestHandler('tools/list', async () => ({ tools }))
    server.setRequestHandler('tools/call', async request => responses[Number(request.params.arguments?.key)]!)
    await server.connect(serverTransport)
    await client.connect(clientTransport)
    return { client, async close() { await client.close(); await server.close() } }
  }
  let current = cold ? undefined : await open('')
  return { name,
    async prepare() { if (cold) current = await open(String(++sequence).padStart(6, '0')) },
    async finish() { await current?.close() },
    async run() {
      const { client } = current!
      const start = performance.now()
      const catalog = await client.listTools()
      const replies = []
      for (let index = 0; index < size; index += 4) {
        replies.push(await client.callTool({ name: 'lookup_' + index, arguments: { key: index } }))
      }
      return { elapsed: performance.now() - start, output: { names: catalog.tools.map(tool => "mcp__fixture__" + tool.name), replies } }
    },
  }
}

async function worker(backend: Backend, iterations: number, pattern: RegExp) {
  const results: Result[] = []
  const load = await selectBackend(backend)
  for await (const workload of workloads(load, pattern)) {
    if (!pattern.test(workload.name)) continue
    let reference: unknown
    const peer = await peerCase(workload.name)
    const peerTimes: number[] = []
    const residuals: number[] = []
    const series: unknown[] = []
    const times: number[] = []
    const warmup = Math.max(5, Math.ceil(iterations / 4))
    for (let index = 0; index < warmup + iterations; index++) {
      beginSample()
      await workload.prepare?.()
      await peer?.prepare?.()
      // Reverse the pair on alternate samples. Never clamp negative residuals.
      let control = index % 2 ? await peer?.run() : undefined
      const { elapsed, output } = await workload.run()
      control ??= await peer?.run()
      await workload.finish?.()
      if (workload.distinct) await peer?.finish?.()
      if (control) {
        if (workload.name.startsWith('mcp-')) {
          const { names, replies } = output as { names: string[]; replies: unknown[] }
          assert.deepEqual(control.output, { names, replies })
        } else if (workload.name.startsWith('a2a-stream/')) {
          assert.deepEqual(control.output, (output as { observed: unknown[] }[]).map(item => item.observed))
        } else assert.equal((control.output as unknown[]).length, 8)
        if (index >= warmup) {
          peerTimes.push(control.elapsed)
          residuals.push(elapsed - control.elapsed)
        }
      }
      if (workload.distinct) {
        if (index >= warmup) series.push(output)
        reference = series
      } else if (index === 0) reference = output
      else if (!isDeepStrictEqual(output, reference)) {
        assert.deepEqual(output, reference, `${backend}: unstable ${workload.name} output`)
      }
      if (index >= warmup) times.push(elapsed)
      endSample()
    }
    if (!workload.distinct) await peer?.finish?.()
    const total = spread(times)
    results.push({
      name: workload.name, output: reference, ...total, opsPerSecond: 1000 / total.medianMs,
      ...(peer && { peer: spread(peerTimes), sdk: spread(residuals) }),
    })
  }
  assert(results.length > 0, 'No matching workload')
  writeFileSync(resolve(outputDir, `p3-boundary-${backend}.samples.bin`), serialize(results))
}

async function main() {
  const args = process.argv.slice(2)
  const profile = args.includes('--profile')
  const iterations = Number(args.find(arg => arg.startsWith('--iterations='))?.split('=')[1] ?? 25)
  const pattern = args.find(arg => arg.startsWith('--workloads='))?.slice('--workloads='.length) ?? '.'
  const suffix = args.find(arg => arg.startsWith('--suffix='))?.slice('--suffix='.length) ?? ''
  assert(args.every(arg => arg === '--profile' || /^--(?:iterations|workloads|suffix)=/.test(arg)), 'Unknown option')
  assert(Number.isSafeInteger(iterations) && iterations >= 5, 'Use at least five measured iterations')
  assert(/^[a-z0-9-]*$/.test(suffix), 'Invalid output suffix')
  mkdirSync(outputDir, { recursive: true })
  const results = new Map<Backend, Map<string, Result>>()
  await runLanes(import.meta.url, backends.map(backend => {
    const flags = profile ? ['--cpu-prof', '--cpu-prof-dir=' + outputDir, `--cpu-prof-name=p3-boundary-${backend}${suffix}.cpuprofile`] : []
    return { flags, argv: ['--worker', backend, String(iterations), pattern] }
  }))
  for (const backend of backends) {
    const measurements: Result[] = deserialize(readFileSync(resolve(outputDir, `p3-boundary-${backend}.samples.bin`)))
    results.set(backend, new Map(measurements.map(result => [result.name, result])))
  }
  const reference = results.get('baseline')!
  const summary = [...reference].map(([name, baseline]) => {
    const timing = (backend: Backend) => {
      const result = results.get(backend)?.get(name)
      assert(result, `${backend}: missing workload ${name}`)
      assert.deepEqual(result.output, baseline.output, `${backend}: output parity for ${name}`)
      const { medianMs, p10Ms, p90Ms, opsPerSecond } = result
      const sdk = result.sdk
      return { medianMs, p10Ms, p90Ms, opsPerSecond, speedup: baseline.medianMs / medianMs,
        ...(sdk && baseline.sdk && { peer: result.peer, sdk: { ...sdk, speedup: sdk.medianMs > 0 && baseline.sdk.medianMs > 0
          ? baseline.sdk.medianMs / sdk.medianMs : null } }),
      }
    }
    return { workload: name, baseline: timing('baseline'), native: timing('native'), wasm: timing('wasm') }
  })
  console.table(summary.filter(row => row.baseline.sdk).map(row => ({
    workload: row.workload,
    ...Object.fromEntries(backends.flatMap(backend => [
      [backend + ' SDK ms', row[backend].sdk?.medianMs], [backend + ' SDK speedup', row[backend].sdk?.speedup],
    ])),
  })))
  // A timed operation is one whole workload at the named scale.
  console.table(summary.map(row => ({
    workload: row.workload,
    ...Object.fromEntries(backends.flatMap(backend => [
      [`${backend} median ms [p10, p90]`, `${row[backend].medianMs.toFixed(3)} [${row[backend].p10Ms.toFixed(3)}, ${row[backend].p90Ms.toFixed(3)}]`],
      [`${backend} ops/s`, Math.round(row[backend].opsPerSecond)],
      [`${backend} speedup`, row[backend].speedup.toFixed(2)],
    ])),
  })))
  const report = {
    node: process.version, platform: process.platform, arch: process.arch, baseline,
    iterations, warmup: Math.max(5, Math.ceil(iterations / 4)), summary,
  }
  writeFileSync(resolve(outputDir, `p3-boundary${suffix}.json`), JSON.stringify(report, null, 2) + '\n')
}

// Separate controls, never used to score a backend. Keep the same awaits,
// result retention and fresh values as the public micro workloads.
async function controls() {
  const request = { provider: 'scripted', model: 'gpt-6-luna', state: 'Process the scripted record', questions: {} }
  const evaluate = async (input: DecisionRequest) => ({ model: input.model, answers: {} })
  const list = () => Promise.resolve([])
  const jobs = [128, 4096].flatMap(size => [
    asyncCalls('direct-callback/' + size, size, () => evaluate(request)),
    asyncCalls('direct-promise/' + size, size, list),
  ])
  const base = pathToFileURL(resolve(workspace, 'packages/code-mode-quickjs/package.json'))
  const pkg = findPackageJSON('quickjs-emscripten', base)
  assert(pkg)
  const manifest = JSON.parse(readFileSync(pkg, 'utf8')) as { exports: { '.': { import: string } } }
  const entry = new URL(manifest.exports['.'].import, pathToFileURL(pkg)).href
  const bootstrap = new URL('data:text/javascript,' + encodeURIComponent(`
    import { parentPort, workerData } from 'node:worker_threads'
    const { getQuickJS } = await import(workerData)
    const vm = (await getQuickJS()).newContext()
    parentPort.postMessage('ready')
    vm.dispose()
  `))
  jobs.push({ name: 'fresh-worker-and-context', async run() {
    const start = performance.now()
    const worker = new Worker(bootstrap, { workerData: entry })
    const output = await new Promise<unknown>((resolve, reject) => {
      worker.once('message', resolve)
      worker.once('error', reject)
      worker.once('exit', code => reject(new Error('QuickJS exited before ready with code ' + code)))
    })
    const elapsed = performance.now() - start
    assert.equal(output, 'ready')
    return { elapsed, output }
  } })
  const samples = jobs.map(() => [] as number[])
  for (let round = 0; round < 30; round++) {
    for (const [index, job] of jobs.entries()) {
      const { elapsed, output } = await job.run()
      if (Array.isArray(output)) assert.equal(output.length, Number(job.name.split('/')[1]))
      if (round >= 10) samples[index]!.push(elapsed)
    }
  }
  console.log(JSON.stringify(Object.fromEntries(jobs.map(({ name }, index) => {
    const times = samples[index]!.sort((a, b) => a - b)
    return [name, { median: (times[9]! + times[10]!) / 2, min: times[0], max: times.at(-1) }]
  }))))
}

// Isolate peer I/O from SDK processing. These measurements never enter the scored lanes.
async function ioControls() {
  const results: Record<string, { median: number; min: number; max: number }> = {}
  async function measure(job: Case) {
    const samples = []
    const first = await job.run()
    for (let i = 0; i < 30; i++) {
      const { elapsed, output } = await job.run()
      assert.deepStrictEqual(output, first.output)
      if (i >= 10) samples.push(elapsed)
    }
    samples.sort((a, b) => a - b)
    results[job.name] = { median: (samples[9]! + samples[10]!) / 2, min: samples[0]!, max: samples[19]! }
  }
  // Isolate the loop, result writes and one short string-to-integer crossing.
  const stage = runtimePackages.find(pkg => pkg.slug === 'sandbox')!.wasmStage
  const wasm = await import(pathToFileURL(resolve(stage, 'sdk.js')).href)
  wasm.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
  const native = createRequire(import.meta.url)(resolve(workspace, 'rust/npm', nativePlatform().suffix, 'sdk.node'))
  const modes = ['read-only', 'workspace-write'] as const
  for (const count of [128, 4096]) {
    await measure(syncCalls('boolean-store/' + count, count, index => index % 2 === 0))
    for (const [name, binding] of [['native', native], ['wasm', wasm]] as const) {
      const rank: (mode: string) => number = binding.sandboxModeRank
      assert.notEqual(rank(modes[0]), rank(modes[1]))
      await measure(syncCalls(name + '-rank/' + count, count, index => rank(modes[index % 2]!)))
      const select: (root: string, selectors: number) => number = binding.sandboxPolicyIndex
      const roots = Array.from({ length: count }, (_, i) => '/workspace/' + String(i + 1).padStart(8, '0'))
      const selectors = [1 | 254 << 8 | 254 << 24, 1 | 254 << 8 | 254 << 16]
      assert.notEqual(select(roots[0]!, selectors[0]!), select(roots[1]!, selectors[1]!))
      await measure(syncCalls(name + '-scalar/' + count, count, i => select(roots[i]!, selectors[i % 2]!)))
    }
  }
  for (const name of ['a2a-request/4', 'a2a-request/96', 'a2a-stream/4', 'a2a-stream/96',
    'mcp-catalog-calls/12', 'mcp-catalog-calls/160']) {
    const peer = await peerCase(name)
    assert(peer)
    try { await measure(peer) } finally { await peer.finish?.() }
  }
  console.log(JSON.stringify(results))
}

if (mode === '--steady' || mode === '--native-frames') {
  assert(backends.includes(selected as Backend))
  const load = await selectBackend(selected as Backend, mode === '--steady')
  assert(workerCount && /^[a-z0-9/-]+$/.test(workerCount))
  let matched = false
  for await (const job of workloads(load, new RegExp('^' + workerCount + '$'))) {
    if (job.name !== workerCount) continue
    assert(!job.distinct && !job.prepare || job.name.startsWith('mcp-catalog-calls/'))
    await steadyProfile(async () => (await job.run()).output)
    matched = true
    break
  }
  assert(matched)
} else if (mode === '--io-controls') {
  await ioControls()
} else if (mode === '--controls') {
  await controls()
} else if (mode === '--diagnose-child') {
  assert(backends.includes(selected as Backend))
  await diagnoseWorker(selected as Backend, new RegExp(workerCount ?? '.*'))
} else if (mode === '--worker') {
  assert(backends.includes(selected as Backend))
  await worker(selected as Backend, Number(workerCount), new RegExp(workerPattern ?? '.'))
} else {
  await main()
}
