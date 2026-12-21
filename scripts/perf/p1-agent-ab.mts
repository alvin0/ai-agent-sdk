import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { performance } from 'node:perf_hooks'
import { fileURLToPath, pathToFileURL } from 'node:url'
import type * as Core from '@alvin0/ai-agent-sdk-core'
import type * as Agent from '@alvin0/ai-agent-sdk-core/agent'
import type * as Tools from '@alvin0/ai-agent-sdk-core/tools'
import { platforms, wasmStage, workspace } from '../rust-build/common.mts'

type Backend = 'typescript' | 'native' | 'wasm'
type SDK = { core: typeof Core; agent: typeof Agent; tools: typeof Tools }
type Workload = { measure(): unknown; check(output: unknown): void }
const baseline = '/tmp/sdk-baseline-65bdc1d'
const candidate = workspace
const directory = resolve(workspace, 'target/perf')
const warmupFloor = Number(process.env.P1_AGENT_WARMUPS ?? 0)
assert(Number.isSafeInteger(warmupFloor) && warmupFloor >= 0, 'P1_AGENT_WARMUPS must be a nonnegative integer')

const engineNames = ['AgentSessionEngine', 'TeamSessionEngine'] as const
type EngineName = typeof engineNames[number]
const engineStarts: Record<EngineName, number> = { AgentSessionEngine: 0, TeamSessionEngine: 0 }

function engineFor(workload: string): EngineName | undefined {
  if (workload.startsWith('team-')) return 'TeamSessionEngine'
  if (workload.startsWith('agent-') || workload.startsWith('program-')) return 'AgentSessionEngine'
  return undefined
}

async function loadSdk(backend: Backend, wrap = (binding: Record<string, unknown>) => binding, prior?: string): Promise<SDK> {
  const dist = resolve(backend === 'typescript' ? baseline : prior ?? candidate, 'packages/core/dist')
  const suffix = process.argv[2] === '--floor' && backend === 'wasm' ? '?floor-wasm' : ''
  const load = (file: string) => import(pathToFileURL(resolve(dist, file)).href + suffix)
  if (backend !== 'typescript') {
    const select = (binding: Record<string, unknown>) => {
      const selected = { ...wrap(binding) }
      for (const name of engineNames) {
        const constructor = selected[name]
        assert(typeof constructor === 'function', 'Missing ' + name)
        selected[name] = new Proxy(constructor, {
          construct(target, args, derived) {
            engineStarts[name]++
            return Reflect.construct(target, args, derived)
          },
        })
      }
      return selected
    }
    const runtime = await load('internal/rust-runtime/index.js')
    if (backend === 'native') {
      const report = process.report.getReport() as { header: { glibcVersionRuntime?: string } }
      const libc = process.platform === 'linux' ? (report.header.glibcVersionRuntime ? 'glibc' : 'musl') : undefined
      const platform = platforms.find(p => p.os === process.platform && p.cpu === process.arch && p.libc === libc)
      assert(platform, 'No native addon for this platform')
      runtime.installRustRuntime(backend, select(createRequire(import.meta.url)(prior ? resolve(prior, 'sdk.node') : resolve(candidate, 'rust/npm', platform.suffix, 'sdk.node'))))
    } else {
      const stage = prior ? resolve(prior, 'sdk-wasm') : wasmStage
      const binding = await import(pathToFileURL(resolve(stage, 'sdk.js')).href)
      binding.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
      runtime.installRustRuntime(backend, select(binding))
    }
    assert.equal(runtime.rustRuntimeBackend(), backend)
  }
  return { core: await load('index.js'), agent: await load('agent.js'), tools: await load('tools.js') }
}

type Capture = (key: string, data: unknown) => void
let capture: Capture | undefined
const usage = { type: 'usage', usage: { inputTokens: 120, outputTokens: 30, totalTokens: 150 } } as const
const textRound = (text: string): Core.StreamChunk[] => [
  { type: 'text-delta', index: 0, text },
  { type: 'block-end', index: 0, block: { type: 'text', text } },
  usage,
  { type: 'finish', reason: { kind: 'stop' } },
]

function agentTurns({ core, agent }: SDK, turns: number, calls: number, stream = false): Workload {
  const rounds = Array.from({ length: turns }, (_, turn) => {
    const chunks: Core.StreamChunk[] = Array.from({ length: calls }, (_, index) => ({
      type: 'block-end', index, block: { type: 'tool-call', id: core.ToolCallId(`turn-${turn}-${index}`),
        name: 'lookup', arguments: JSON.stringify({ index }) },
    }))
    chunks.push(usage, { type: 'finish', reason: { kind: 'tool-calls' } })
    return [chunks, textRound(`Finished page ${turn}.`)]
  }).flat()
  const tool = agent.defineTool({
    name: 'lookup', description: 'Look up a row in the local report.',
    parameters: { type: 'object', required: ['index'], properties: { index: { type: 'integer' } } },
    parse(value) {
      assert(value && typeof value === 'object' && 'index' in value && typeof value.index === 'number')
      return value.index
    },
    execute: index => ({ row: index }),
  })
  const definition = agent.defineAgent({
    id: 'report-reader', provider: 'benchmark', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Read the requested records and summarize each page.', tools: [tool], compaction: false,
  })
  return {
    async measure() {
      let round = 0
      const receipts: (readonly [string, boolean | undefined, readonly Core.ContentBlock[]])[] = []
      const registry = new core.ModelRegistry()
      registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
        override async *stream(options: Core.GenerateOptions): AsyncIterable<Core.StreamChunk> {
          capture?.("request", options)
          if (round % 2 === 1) {
            const prefix = `turn-${Math.floor(round / 2)}-`
            const received: typeof receipts = []
            for (let end = options.messages.length - 1; end >= 0 && received.length < calls; end--) {
              const message = options.messages[end]
              assert(message)
              for (const block of message.content) {
                if (block.type === 'tool-result' && block.toolCallId.startsWith(prefix)) {
                  received.push([block.toolCallId, block.isError, block.content])
                }
              }
            }
            receipts.push(...received.reverse())
          }
          const chunks = rounds[round++]
          assert(chunks, 'Unexpected scripted model request')
          yield* chunks
        }
      }())
      const session = definition.createSession({ registry })
      const replies = []
      const accounting = []
      const events: { text: string[]; toolCalls: string[]; kinds: string[] }[] = []
      try {
        for (let turn = 0; turn < turns; turn++) {
          const input = `Read page ${turn}.`
          const response = stream ? await (async () => {
            const run = session.stream(input)
            const text = []
            const toolCalls = []
            const kinds: string[] = []
            for await (const event of run) {
              capture?.("event" + turn, event)
              kinds.push(event.type)
              if (event.type === "text-delta") text.push(event.text)
              if (event.type === "tool-call") toolCalls.push(event.call.callId)
            }
            events.push({ text, toolCalls, kinds })
            return run.result
          })() : await session.run(input)
          capture?.("response", response)
          replies.push([response.text, response.outcome.reason.kind])
          const { steps, toolCalls, usage } = response.outcome
          accounting.push({ steps, toolCalls, usage })
        }
        return { replies, receipts, accounting, round, ...(stream ? { events } : {}) }
      } finally {
        await session.close()
      }
    },
    check(output) {
      assert(output && typeof output === 'object' && 'replies' in output && 'receipts' in output && 'round' in output)
      assert.deepEqual(output.replies, Array.from({ length: turns }, (_, turn) => [`Finished page ${turn}.`, 'completed']))
      assert(Array.isArray(output.receipts))
      assert.equal(output.receipts.length, calls * turns)
      assert(output.receipts.every(receipt => receipt[1] !== true))
      assert.equal(output.round, turns * 2)
    },
  }
}

function historyProjection({ core, agent }: SDK, count: number): Workload {
  const message = (id: string, text: string) => ({ ...core.createTextMessage(text), id: id as Core.Message['id'] })
  const entries: Agent.HistoryEntry[] = Array.from({ length: count }, (_, index) => ({
    seq: index + 1,
    event: { kind: 'user', message: message(`note-${index}`, `Finding ${index} about the cache rollout.`) },
    surfaceOp: 'append',
  }))
  const summaries = count / 32
  for (let group = 0; group < summaries; group++) {
    const from = group * 16 + 1
    const to = from + 15
    const targets = Array.from({ length: 16 }, (_, offset) => from + offset)
    entries.push({
      seq: entries.length + 1,
      event: { kind: 'user', message: message(`summary-${group}`, `Summary of findings ${from} to ${to}.`) },
      surfaceOp: { op: 'replace', from, to, ...(group % 2 ? { targets } : {}) },
    })
  }
  return {
    measure: () => agent.projectHistorySurface(entries),
    check(output) {
      assert(Array.isArray(output))
      assert.equal(output.length, count / 2 + summaries)
      assert.equal(output[0]?.message.id, 'summary-0')
      assert.equal(output.at(-1)?.message.id, `note-${count - 1}`)
    },
  }
}

function toolArguments({ core, tools }: SDK, rows: number): Workload {
  const catalog = new tools.ToolRegistry()
  catalog.register(tools.defineToolFromSchema({
    jsonSchema: {
      type: 'object', required: ['rows'], additionalProperties: false,
      properties: { rows: { type: 'array', minItems: 1, maxItems: 1024, items: {
        type: 'object', required: ['source', 'score'], additionalProperties: false,
        properties: { source: { type: 'string', enum: ['cache', 'origin'] }, score: { type: 'integer', minimum: 0 } },
      } } },
    },
    parse(value) {
      assert(value && typeof value === 'object' && 'rows' in value)
      assert(Array.isArray(value.rows) && value.rows.length > 0 && value.rows.length <= 1024)
      const rows: unknown[] = value.rows
      for (const row of rows) {
        if (!row || typeof row !== 'object' || !('source' in row) || !('score' in row)
          || (row.source !== 'origin' && row.source !== 'cache') || typeof row.score !== 'number'
          || !Number.isInteger(row.score) || row.score < 0) {
          throw new TypeError('Expected source and a nonnegative integer score')
        }
      }
      return value
    },
  }, {
    name: 'filter_observations', description: 'Filter a batch of rows by source and measured score.',
    execute: () => 'prepared',
  }))
  const valid = Array.from({ length: rows }, (_, index) => ({ source: index % 2 ? 'origin' : 'cache', score: index }))
  const invalid = [...valid.slice(0, -1), { source: 'cache', score: -1 }]
  const signal = new AbortController().signal
  const options = [valid, invalid].map(payload => ({
    catalog, signal, position: { turn: 1, step: 1 },
    call: { callId: core.ToolCallId('observations'), toolName: 'filter_observations', rawArguments: JSON.stringify({ rows: payload }) },
  }))
  return {
    measure: () => options.map(input => tools.prepareToolCall(input)),
    check(output) {
      assert(Array.isArray(output))
      assert.deepEqual(output[0]?.context.args, { rows: valid })
      assert.equal(output[0]?.argumentFailure, undefined)
      assert.equal(output[1]?.argumentFailure?.error.code, 'INVALID_ARGUMENTS')
    },
  }
}

function programTurn({ core, agent }: SDK, read?: (args: unknown) => { row: number } | Promise<{ row: number }>): Workload {
  return {
    async measure() {
      const tools = new agent.ToolRegistry()
      const replies: Agent.ExperimentalNestedToolResult[] = []
      const toolNames: string[][] = []
      tools.register(agent.defineTool({
        name: 'read', description: 'Read a row', parameters: { type: 'object' },
        execute: read ?? ((args: unknown) => {
          assert(args && typeof args === 'object' && 'row' in args && typeof args.row === 'number')
          return { row: args.row }
        }),
      }))
      tools.register(agent.defineTool({
        name: 'program', description: 'Read four rows', parameters: { type: 'object' },
        async execute(_args: unknown, context) {
          const port = agent.experimentalNestedToolPort(context)
          assert(port, 'Expected the program grant on the execution context')
          for (let row = 0; row < 4; row++) replies.push(await port.call('read', { row }))
          return { rows: replies.length }
        },
      }))
      const registry = new core.ModelRegistry()
      registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
        override async *stream(options: Core.GenerateOptions): AsyncIterable<Core.StreamChunk> {
          capture?.("request", options)
          toolNames.push(options.tools?.map(tool => tool.name) ?? [])
          if (toolNames.length === 1) {
            yield { type: 'block-end', index: 0, block: {
              type: 'tool-call', id: core.ToolCallId('program-1'), name: 'program', arguments: '{}',
            } }
            yield usage
            yield { type: 'finish', reason: { kind: 'tool-calls' } }
          } else {
            yield* textRound('Four rows checked.')
          }
        }
      }())
      const history = new agent.History()
      history.append({ kind: 'user', message: core.createTextMessage('Check the rows.') })
      for await (const event of agent.runTurn({
        config: { provider: 'benchmark', model: 'gpt-6-luna' }, registry, history, tools,
        experimentalPrograms: [{ tool: 'program', allow: ['read'], maxCalls: 4, exposure: 'code-only' }],
      })) {
        capture?.("program", event)
        if (event.type === 'turn-end') {
          return { replies, toolNames, text: event.outcome.text, reason: event.outcome.reason.kind }
        }
      }
      throw new Error('Missing turn-end event')
    },
    check(output) {
      assert.deepEqual(output, {
        text: 'Four rows checked.', reason: 'completed', toolNames: [['program'], ['program']],
        replies: Array.from({ length: 4 }, (_, row) => ({ ok: true, value: { row }, schema: 'unchecked' })),
      })
    },
  }
}

function managedRound({ core, agent }: SDK, workers: number, factory = false): Workload {
  const lead = agent.defineAgent({
    id: 'lead', provider: 'benchmark', model: 'gpt-6-luna', mode: 'basic',
    instructions: 'Summarize the audit findings.', compaction: false,
  })
  return {
    async measure() {
      const registry = new core.ModelRegistry()
      registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
        override async *stream(options: Core.GenerateOptions): AsyncIterable<Core.StreamChunk> {
          capture?.("request", options)
          const worker = /You are managed worker '([^']+)'/.exec(options.system ?? '')?.[1]
          yield* textRound(worker ? `${worker} verified its audit slice.` : 'Audit complete.')
        }
      }())
      const team = agent.createManagedAgentTeam({ registry, lead, delegationMode: 'explicit', maxWorkers: workers,
        collaboration: false,
        ...(factory ? { workerSessionOptionsFactory: () => ({ compaction: false as const }) } : {}),
      })
      try {
        const roster = await Promise.all(Array.from({ length: workers }, (_, index) =>
          team.spawn({ name: `audit_${index}`, task: `Audit slice ${index}.`, context: 'fresh' })))
        capture?.("roster", roster)
        const reports = await Promise.all(roster.map(worker => team.awaitWorker(worker.name)))
        const response = await team.run('Summarize the reports.')
        capture?.("reports", reports)
        capture?.("response", response)
        return { lead: [response.text, response.outcome.reason.kind],
          reports: reports.map(report => [report?.succeeded, report?.text]) }
      } finally {
        await team.dispose()
        await team.team.dispose()
      }
    },
    check(output) {
      assert(output && typeof output === 'object' && 'lead' in output && 'reports' in output)
      assert.deepEqual(output.lead, ['Audit complete.', 'completed'])
      assert.deepEqual(output.reports, Array.from({ length: workers }, (_, index) =>
        [true, `audit_${index} verified its audit slice.`]))
    },
  }
}

// Public tool preparation includes host objects and callbacks. Compare all
// prepared argument/result data, plus the tool and invocation identifiers.
function stableOutput(name: string, output: unknown): unknown {
  if (name.startsWith('schema-') && Array.isArray(output)) {
    return (output as Agent.PreparedToolCall[]).map(({ context, argumentFailure, mode }) =>
      ({ args: context.args, name: context.toolName, callId: context.callId, argumentFailure, mode }))
  }
  return output
}

const cases = {
  'agent-3x4': { create: (sdk: SDK) => agentTurns(sdk, 3, 4), iterations: 12 },
  'agent-stream-3x4': { create: (sdk: SDK) => agentTurns(sdk, 3, 4, true), iterations: 12 },
  'agent-8x12': { create: (sdk: SDK) => agentTurns(sdk, 8, 12), iterations: 5 },
  'history-128': { create: (sdk: SDK) => historyProjection(sdk, 128), iterations: 200 },
  'history-4096': { create: (sdk: SDK) => historyProjection(sdk, 4096), iterations: 12 },
  'schema-16': { create: (sdk: SDK) => toolArguments(sdk, 16), iterations: 600 },
  'schema-768': { create: (sdk: SDK) => toolArguments(sdk, 768), iterations: 40 },
  'team-3': { create: (sdk: SDK) => managedRound(sdk, 3), iterations: 12 },
  'team-3-factory': { create: (sdk: SDK) => managedRound(sdk, 3, true), iterations: 12 },
  'program-4': { create: programTurn, iterations: 12 },
  'team-12': { create: (sdk: SDK) => managedRound(sdk, 12), iterations: 5 },
}
const diagnosticCases: Readonly<Record<string, (sdk: SDK) => Workload>> = {
  ...Object.fromEntries(Object.entries(cases).map(([name, plan]) => [name, plan.create])),
  'agent-3x12': sdk => agentTurns(sdk, 3, 12),
  'agent-8x4': sdk => agentTurns(sdk, 8, 4),
}
type Case = keyof typeof cases
const backends = ['typescript', 'native', 'wasm'] as const
const median = (samples: number[]) => {
  const ordered = samples.toSorted((a, b) => a - b)
  const low = ordered[Math.floor((ordered.length - 1) / 2)]
  const high = ordered[Math.floor(ordered.length / 2)]
  assert(low !== undefined && high !== undefined, 'Missing timing samples')
  return (low + high) / 2
}
const canonicalJson = (value: unknown) => JSON.stringify(value, (_, item: unknown) =>
  item !== null && typeof item === 'object' && !Array.isArray(item)
    ? Object.fromEntries(Object.entries(item).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0))
    : item)

type Result = { digest: string; samples: number[] }

async function measure(backend: Backend, names: readonly Case[], rounds: number) {
  const sdk = await loadSdk(backend)
  const results: Partial<Record<Case, Result>> = {}
  for (const name of names) {
    const { create, iterations } = cases[name]
    const workload = create(sdk)
    const engine = engineFor(name)
    const before = engine === undefined ? undefined : engineStarts[engine]
    let output = await workload.measure()
    if (engine !== undefined && before !== undefined && backend !== 'typescript') {
      assert.equal(engineStarts[engine] - before, 1, name + ' must use the default Rust engine')
    }
    workload.check(output)
    const expected = stableOutput(name, output)
    const warmups = Math.max(warmupFloor, 4, Math.ceil(iterations / 2))
    for (let i = 0; i < warmups; i++) await workload.measure()
    const samples = []
    for (let round = 0; round < rounds; round++) {
      globalThis.gc?.()
      const start = performance.now()
      for (let i = 0; i < iterations; i++) output = await workload.measure()
      samples.push((performance.now() - start) / iterations)
      assert.deepEqual(stableOutput(name, output), expected)
    }
    results[name] = { digest: createHash('sha256').update(canonicalJson(expected)).digest('hex'), samples }
  }
  return results
}

// Arch16 uses these exact fixtures, including their output checks.
export { cases, loadSdk, programTurn, stableOutput, canonicalJson, engineFor, engineStarts }

if (import.meta.main) {
const [mode, selected, ...filters] = process.argv.slice(2)
// Feature evidence only. The pre-migration SDK has no team-memory contract.
if (mode === '--team-memory' || mode === '--team-board') {
  const board = mode === '--team-board'
  assert(selected === 'native' || selected === 'wasm')
  const { agent, core } = await loadSdk(selected)
  const lead = agent.defineAgent({ id: 'lead', model: 'gpt-6-luna', provider: 'benchmark', mode: 'basic',
    instructions: 'Summarize the evidence.', compaction: false })
  async function run() {
    const registry = new core.ModelRegistry()
    let turn = 0
    registry.registerAdapter(['benchmark'], new class extends core.ModelAdapter {
      override async *stream(options: Core.GenerateOptions): AsyncIterable<Core.StreamChunk> {
        const worker = turn < 2
        if (turn++ % 2 === 0) {
          const name = board ? (worker ? 'post' : 'read_post') : (worker ? 'memory_note' : 'memory_read')
          const args = board
            ? worker ? { channel: 'audit', request_id: 'finding', text: 'audit passed', mentions: ['/root'] } : { post_id: 'p1' }
            : worker ? { kind: 'fact', text: 'audit passed' } : { query: 'audit', limit: 1 }
          yield { type: 'block-end', index: 0, block: { type: 'tool-call',
            id: core.ToolCallId(name), name, arguments: JSON.stringify(args) } }
          yield { type: 'finish', reason: { kind: 'tool-calls' } }
        } else {
          if (!worker) {
            const result = options.messages.flatMap(row => row.content).filter(b => b.type === 'tool-result').at(-1)
            const text = result?.content.find(b => b.type === 'text')
            assert(text?.type === 'text' && text.text.includes('/root/audit') && text.text.includes('audit passed'))
          }
          yield* textRound(worker ? 'verified' : 'complete')
        }
      }
    }())
    const team = agent.createManagedAgentTeam({ registry, lead, delegationMode: 'explicit',
      ...(board ? { messageBoard: { channels: [{ name: 'audit' }] } } : { memory: {} }) })
    try {
      await team.spawn({ name: 'audit', task: 'audit', ...(board ? {} : { fork: 'memory' as const }) })
      const report = await team.awaitWorker('audit')
      const response = await team.run('summarize')
      assert.deepEqual([turn, report?.text, response.text], [4, 'verified', 'complete'])
    } finally {
      await team.dispose()
      await team.team.dispose()
    }
  }
  for (let i = 0; i < 24; i++) await run()
  const samples = []
  for (let i = 0; i < 24; i++) {
    const start = performance.now()
    for (let j = 0; j < 12; j++) await run()
    samples.push((performance.now() - start) / 12)
  }
  console.log(JSON.stringify({ backend: selected, median: median(samples), samples }))
  process.exit(0)
}
if (mode === '--floor') {
  const { floor } = await import('./p1-floor.mts')
  await floor(loadSdk, (name, sdk, record) => {
    capture = record
    return cases[name].create(sdk)
  })
  process.exit(0)
}
if (mode === '--public-reads') {
  assert(selected === 'typescript' || selected === 'native' || selected === 'wasm')
  const { publicGetters } = await import('./p1-public-getters.mts')
  const dist = resolve(selected === 'typescript' ? baseline : candidate, 'packages/core/dist')
  const load = (file: string) => import(pathToFileURL(resolve(dist, file)).href)
  console.log(JSON.stringify(await publicGetters(await loadSdk(selected), await load('embedding.js'), await load('provider.js'))))
  process.exit(0)
}
if (mode === '--getters') {
  const { admissionTrace } = await import('./p1-admission-trace.mts')
  const trace = async (lane: Backend) => {
    const sdk = await loadSdk(lane)
    const { roleGetters, teamGetters } = await import('./p1-public-getters.mts')
    return {
      ...await admissionTrace(sdk),
      duplicateRoles: roleGetters(sdk),
      standardTeam: await teamGetters(sdk, false),
      factoryTeam: await teamGetters(sdk, true),
      nestedTeam: await teamGetters(sdk, false, true),
      nestedFactoryTeam: await teamGetters(sdk, true, true),
    }
  }
  assert(selected === 'native' || selected === 'wasm')
  const expected = await trace('typescript')
  assert.deepEqual(await trace(selected), expected)
  console.log(JSON.stringify(expected))
  process.exit(0)
}
// Repeat noisy comparisons with adjacent samples, one backend per process.
// The archived root holds packages/core/dist, sdk.node and sdk-wasm from
// a single earlier build. Never load a new protocol with an older carrier.
if (mode === '--host-pair') {
  assert(selected === 'native' || selected === 'wasm')
  const [previous, order, ...requested] = filters
  assert(previous && (order === 'before' || order === 'after'))
  const names = (requested.length ? requested : Object.keys(cases)) as Case[]
  assert(names.every(name => Object.hasOwn(cases, name)))
  const rounds = Number(process.env.P1_AGENT_ROUNDS ?? 24)
  assert(Number.isSafeInteger(rounds) && rounds > 0)
  const reference = await loadSdk('typescript')
  const first = await loadSdk(selected, undefined, order === 'before' ? previous : undefined)
  const second = await loadSdk(selected, undefined, order === 'after' ? previous : undefined)
  assert.notEqual(first.agent.defineAgent, second.agent.defineAgent)
  const lanes = order === 'before' ? [first, second] as const : [second, first] as const
  const rows = {}
  for (const name of names) {
    const { create, iterations } = cases[name]
    const original = create(reference)
    const expected = await original.measure()
    original.check(expected)
    const projection = stableOutput(name, expected)
    const workloads = [create(lanes[0]), create(lanes[1])] as const
    const before: number[] = []
    const after: number[] = []
    for (const index of [0, 1] as const) {
      const engine = engineFor(name)
      const opened = engine && engineStarts[engine]
      const output = await workloads[index].measure()
      if (engine) assert.equal(engineStarts[engine], Number(opened) + 1)
      workloads[index].check(output)
      assert.deepEqual(stableOutput(name, output), projection)
    }
    const warmups = Math.max(warmupFloor, 90, Math.ceil(iterations / 2))
    for (let i = 0; i < warmups; i++) {
      await workloads[0].measure()
      await workloads[1].measure()
    }
    for (let i = 0; i < rounds; i++) {
      for (const index of (i % 2 === 0) === (order === 'before') ? [0, 1] as const : [1, 0] as const) {
        const workload = workloads[index]
        let output: unknown
        const start = performance.now()
        for (let j = 0; j < iterations; j++) output = await workload.measure()
        const elapsed = (performance.now() - start) / iterations
        if (index === 0) before.push(elapsed)
        else after.push(elapsed)
        assert.deepEqual(stableOutput(name, output), projection)
      }
    }
    Object.assign(rows, { [name]: { before, after, digest: createHash('sha256').update(canonicalJson(projection)).digest('hex') } })
  }
  console.log(JSON.stringify(rows))
  process.exit(0)
}
const names = (mode === '--child' || mode === '--diagnose-child' ? filters : process.argv.slice(2)) as Case[]
assert(names.every(name => Object.hasOwn(mode === '--diagnose-child' ? diagnosticCases : cases, name)), 'Unknown workload')
const selection = names.length ? names : Object.keys(cases) as Case[]
if (mode === '--diagnose-child') {
  const backend = backends.find(value => value === selected)
  assert(backend, 'Expected typescript, native or wasm')
  const { diagnose, installHostProbes, instrumentBinding } = await import('./diagnose-probes.mts')
  const restore = installHostProbes()
  const sdk = await loadSdk(backend, instrumentBinding)
  const results = {}
  const budgetFailures: string[] = []
  for (const name of selection) {
    const create = diagnosticCases[name]
    assert(create)
    const workload = create(sdk)
    const expected = await workload.measure()
    workload.check(expected)
    const { output, ...trace } = await diagnose(() => workload.measure())
    const engine = engineFor(name)
    if (engine !== undefined && backend !== 'typescript') {
      assert.equal(trace.counters.entries['new ' + engine]?.count, 1, 'Expected the default Rust run engine')
      if (name === 'agent-stream-3x4') {
        assert.equal(trace.counters.entries['AgentSessionEngine.startAttached']?.count, 3)
        assert.equal(trace.counters.entries['new RunEventsHandle']?.count ?? 0, 0)
        assert.equal(trace.counters.entries['RunEventsHandle.take']?.count ?? 0, 0)
      }
      assert.equal(trace.counters.families['coreJsGlue / sessionRunHandle']?.count ?? 0, 0, 'Legacy agent start')
      if (name === 'agent-3x4' || name === 'team-3') {
        const entries = Object.values(trace.counters.entries).reduce((sum, entry) => sum + entry.count, 0)
        if (entries > 1_500) budgetFailures.push(`${name} used ${entries} binding entries`)
        assert(Array.isArray(trace.rustOperations), 'Build diagnostics probes before checking the Js operation budget')
        const rows = trace.rustOperations as [string, string, number][]
        const operations = rows.reduce((sum, [, , count]) => sum + count, 0)
        if (operations > 6_000) budgetFailures.push(`${name} used ${operations} Js trait operations`)
      }
    }
    const stable = stableOutput(name, output)
    assert.deepEqual(stable, stableOutput(name, expected))
    const digest = createHash('sha256').update(canonicalJson(stable)).digest('hex')
    Object.assign(results, { [name]: { digest, ...trace } })
  }
  restore()
  console.log(JSON.stringify(results))
  assert.equal(budgetFailures.length, 0, budgetFailures.join("\n"))
} else if (mode === '--child') {
  const backend = backends.find(value => value === selected)
  assert(backend, 'Expected typescript, native or wasm')
  const rounds = Number(process.env.P1_AGENT_ROUNDS ?? 3)
  assert(Number.isSafeInteger(rounds) && rounds > 0, 'P1_AGENT_ROUNDS must be a positive integer')
  console.log(JSON.stringify(await measure(backend, selection, rounds)))
} else {
  const results = new Map<Backend, Partial<Record<Case, Result>>>()
  for (let rotation = 0; rotation < backends.length; rotation++) {
    for (let offset = 0; offset < backends.length; offset++) {
      const backend = backends[(rotation + offset) % backends.length]
      assert(backend)
      const child = spawnSync(process.execPath, ['--expose-gc', fileURLToPath(import.meta.url), '--child', backend, ...selection],
        { encoding: 'utf8' })
      if (child.error) throw child.error
      assert.equal(child.status, 0, `${backend}: ${child.stderr}`)
      const next = JSON.parse(child.stdout) as Record<Case, Result>
      const previous = results.get(backend) ?? {}
      for (const name of selection) {
        const prior = previous[name]
        if (prior) {
          assert.equal(next[name].digest, prior.digest, `${backend} ${name} result drifted`)
          prior.samples.push(...next[name].samples)
        } else previous[name] = next[name]
      }
      results.set(backend, previous)
    }
  }
  const rows = selection.map(name => {
    const reference = results.get('typescript')?.[name]
    assert(reference)
    const lanes = Object.fromEntries(backends.map(backend => {
      const result = results.get(backend)?.[name]
      assert(result)
      assert.equal(result.digest, reference.digest, `${backend} ${name} differs from baseline`)
      const ms = median(result.samples)
      return [backend, { medianMs: ms, minMs: Math.min(...result.samples), maxMs: Math.max(...result.samples),
        opsPerSecond: 1000 / ms, speedup: median(reference.samples) / ms, samplesMs: result.samples }] as const
    }))
    return { workload: name, iterationsPerSample: cases[name].iterations, outputSha256: reference.digest, lanes }
  })
  mkdirSync(directory, { recursive: true })
  writeFileSync(resolve(directory, 'p1-agent.json'), JSON.stringify({ node: process.version, baseline, candidate, warmupFloor, rows }, null, 2) + '\n')
  console.table(rows.flatMap(({ workload, lanes }) => Object.entries(lanes).map(([backend, stats]) =>
    ({ workload, backend, medianMs: stats.medianMs.toFixed(3), minMs: stats.minMs.toFixed(3),
      maxMs: stats.maxMs.toFixed(3), opsPerSecond: stats.opsPerSecond.toFixed(1), speedup: stats.speedup.toFixed(2) }))))
}
}
