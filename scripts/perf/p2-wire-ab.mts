import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { Worker, workerData } from 'node:worker_threads'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { deserialize, serialize } from 'node:v8'
import type { Message, TextBlock } from '@alvin0/ai-agent-sdk-core'
import { nativePlatform, runtimePackage, workspace } from '../rust-build/common.mts'
import { diagnose, installHostProbes, instrumentBinding } from './diagnose-probes.mts'

const baseline = '/tmp/sdk-baseline-65bdc1d'
const output = resolve(workspace, 'target/perf')
const chatPackage = 'protocol-openai-chat-completions'
const requestTypical = [48, 24] as const
const requestStress = [350, 150] as const
const backends = ['ts', 'native', 'wasm'] as const
type Backend = typeof backends[number]
type Chat = typeof import('../../packages/protocol-openai-chat-completions/src/index.ts')
type Http = typeof import('../../packages/provider-http/src/index.ts')
type Agent = typeof import('@alvin0/ai-agent-sdk-core/agent')
type Core = typeof import('@alvin0/ai-agent-sdk-core')
type Provider = typeof import('@alvin0/ai-agent-sdk-core/provider')
type Embedding = typeof import('@alvin0/ai-agent-sdk-core/embedding')

const requestedIterations = Number(process.env.P2_WIRE_ITERATIONS ?? 35)
assert(Number.isSafeInteger(requestedIterations) && requestedIterations >= 15)
const warmup = 10
const filter = process.env.P2_WIRE_WORKLOAD
const profile = process.env.P2_WIRE_CPU_PROFILE
assert(profile === undefined || /^[\w-]+$/.test(profile))

function dist<T>(backend: Backend, pkg: string, entry: string): Promise<T> {
  const root = backend === 'ts' ? baseline : workspace
  return import(pathToFileURL(resolve(root, 'packages', pkg, 'dist', entry)).href) as Promise<T>
}

async function install(backend: Exclude<Backend, 'ts'>, trace: boolean) {
  const wrap = <T extends Record<string, unknown>>(binding: T): T => trace ? instrumentBinding(binding) : binding
  const addon = backend === 'native'
    ? wrap(createRequire(import.meta.url)(resolve(workspace, 'rust/npm', nativePlatform().suffix, 'sdk.node')))
    : undefined
  async function binding(slug: string) {
    if (addon !== undefined) return addon
    const stage = runtimePackage(slug).wasmStage
    const wasm = await import(pathToFileURL(resolve(stage, 'sdk.js')).href)
    wasm.initSync({ module: readFileSync(resolve(stage, 'sdk_bg.wasm')) })
    return wrap(wasm)
  }
  const core = await dist<typeof import('../../packages/core/src/internal/rust-runtime/index.ts')>(
    backend, 'core', 'internal/rust-runtime/index.js')
  core.installRustRuntime(backend, await binding('core'), backend === 'wasm')
  const chat = await dist<typeof import('../../packages/protocol-openai-chat-completions/src/internal/rust-runtime.ts')>(
    backend, chatPackage, 'internal/rust-runtime/index.js')
  assert(chat.installRustRuntime(backend, await binding(chatPackage)))
  return () => {
    assert.equal(core.rustRuntimeBackend(), backend)
    assert.equal(chat.rustRuntimeBackend(), backend)
  }
}

function streamEvents(sse: Http, bytes: Uint8Array, activity: () => void) {
  let offset = 0
  const stream = new ReadableStream<Uint8Array>({
    pull(controller) {
      if (offset === bytes.length) return controller.close()
      const chunk = bytes.subarray(offset, offset + 8191)
      offset += chunk.length
      controller.enqueue(chunk)
    },
  })
  return sse.parseSse(stream, activity)
}

async function collect<T>(stream: AsyncIterable<T>): Promise<T[]> {
  const items: T[] = []
  for await (const item of stream) items.push(item)
  return items
}

function streamInput(size: number): Uint8Array {
  const frames: string[] = [': ready\r\n\r\n']
  const push = (value: unknown) => frames.push(`data: ${JSON.stringify(value)}\r\n\r\n`)
  const delta = (value: unknown) => push({ id: 'offline', choices: [{ index: 0, delta: value }] })
  for (let i = 0; i < size; i++) {
    delta(i < size / 4 ? { reasoning_content: `checking ${i} — ` } : { content: `fragment ${i} 🧪 ` })
    if (i % 100 === 0) frames.push(': keep-alive\n\n')
  }
  for (let tool = 0; tool < 5; tool++) {
    delta({ tool_calls: [{ index: tool, id: `call_${tool}`, function: { name: 'lookup', arguments: '{"items":[' } }] })
    for (let i = 0; i < size / 50; i++) {
      delta({ tool_calls: [{ index: tool, function: { arguments: `${i === 0 ? '' : ','}${i}` } }] })
    }
    delta({ tool_calls: [{ index: tool, function: { arguments: ']}' } }] })
  }
  push({ choices: [{ index: 0, finish_reason: 'tool_calls' }] })
  push({ choices: [], usage: { prompt_tokens: 400, completion_tokens: size, total_tokens: size + 400 } })
  frames.push('data: [DONE]\n\n')
  return new TextEncoder().encode(frames.join(''))
}

function requestInput(core: Core, turns: number, toolCount: number, revision = ''): Parameters<Chat['serializeChatCompletionsRequest']>[0] {
  const messages: Message[] = []
  const text = (text: string): TextBlock => ({ type: 'text', text })
  const source = { kind: 'model' as const, provider: 'offline', model: 'gpt-6-luna', replayState: {} }
  for (let index = 0; index < turns; index++) {
    messages.push({ id: core.MessageId(`user-${index}`), role: 'user', source: { kind: 'user' },
      content: [text(`Turn ${index}. ${'Review the evidence and explain what changed. '.repeat(12)} Record from Hà Nội.`)] })
    if (index % 4 === 0) {
      const id = core.ToolCallId(`call_${index}`)
      messages.push(
        { id: core.MessageId(`call-${index}`), role: 'assistant', source, content: [
          { type: 'reasoning', text: 'Verify the supplied record before replying.', providerState: {
            protocol: 'openai-chat-completions', field: 'reasoning_content', model: 'gpt-6-luna',
          } },
          { type: 'tool-call', id, name: 'lookup_0', arguments: JSON.stringify({ query: `record ${index}` }) },
        ] },
        { id: core.MessageId(`tool-${index}`), role: 'user', source: { kind: 'tool', callId: id }, content: [
          { type: 'tool-result', toolCallId: id, content: [text('The record matched the current revision.')] },
        ] },
      )
    }
    messages.push({ id: core.MessageId(`assistant-${index}`), role: 'assistant', source,
      content: [text('The evidence supports the updated conclusion. '.repeat(12))] })
  }
  const tools = Array.from({ length: toolCount }, (_, index) => ({
    name: `lookup_${index}`,
    description: `Look up a record in dataset ${index}.${revision}`,
    parameters: { type: 'object', properties: { dataset: { type: 'string' },
      query: { type: 'string', ...(revision && { description: revision }) }, filters: { type: 'array', items: { type: 'string' } } }, required: ['query'] },
  }))
  return {
    model: { id: 'gpt-6-luna', provider: 'offline', name: 'Offline' },
    options: { provider: 'offline', model: 'gpt-6-luna', messages, tools, system: 'Cite the supplied evidence.' },
    maxTokens: 4096,
  }
}

interface Workload {
  prepare?: () => void
  name: string
  run(): unknown | Promise<unknown>
}

function httpSessionFixture(core: Core, agent: Agent, http: Http, chat: Chat) {
  const reply = [
    'data: {"choices":[{"index":0,"delta":{"content":"Checked."}}]}',
    'data: {"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}',
    'data: {"choices":[],"usage":{"prompt_tokens":99,"completion_tokens":3,"total_tokens":102}}',
    'data: [DONE]',
    '',
  ].join('\n\n')
  const registry = new core.ModelRegistry()
  let bodies: string[] = []
  registry.registerAdapter(['offline'], http.createHttpProvider({
    displayName: 'Offline',
    baseUrl: 'https://fixture.invalid',
    protocol: chat.openAiChatCompletionsProtocol,
    models: [{ id: 'gpt-6-luna' }],
    auth: { kind: 'none' },
    fetch: async (_input, init) => {
      assert(typeof init?.body === 'string', 'Expected the built-in HTTP provider to send a body string')
      bodies.push(init.body)
      return new Response(reply, { headers: { 'content-type': 'text/event-stream' } })
    },
  }))
  const definition = agent.defineAgent({
    id: 'request-session', mode: 'basic', provider: 'offline', model: 'gpt-6-luna',
    instructions: 'Check the supplied evidence.', compaction: false, memory: { autoCaptureObjective: false },
  })
  return async (inputs: readonly string[]) => {
    bodies = []
    const session = definition.createSession({ registry })
    const text: string[] = []
    try {
      for (const input of inputs) {
        const response = await session.run(input)
        assert.equal(response.text, 'Checked.')
        text.push(response.text)
      }
      assert.equal(bodies.length, inputs.length)
      return { bodies, text }
    } finally {
      await session.close()
    }
  }
}

function jsonPayload(stress: boolean) {
  return Array.from({ length: stress ? 7000 : 450 }, (_, i) => ({
      id: i, route: 'lookup', result: { rows: [{ title: `Evidence ${i} 🧪`, tags: ['validated', 'recent'],
        source: { available: true, path: `records/${i}`, notes: null } }], metrics: [0.125, i, 1] },
    }))
}

// Compare both public projections against the installed TS baseline before
// measurement. Whole-input serialization would trigger the poisoned hooks.
async function checkMessageReads(chat: Chat, core: Core) {
  const baselineChat = await dist<Chat>('ts', chatPackage, 'index.js')
  function observe(api: Chat, body: boolean) {
    const log: string[] = []
    const input = requestInput(core, 1, 0)
    const ignored = () => { log.push('toJSON'); return null }
    const block = {
      get type() { log.push('type'); return 'text' as const },
      get text() { log.push('text'); return 'a\n🌍' },
      toJSON: ignored,
    }
    const message = {
      ...input.options.messages[0]!,
      get role() { log.push('role'); return 'user' as const },
      get content() { log.push('content'); return [block] },
      get source() { log.push('source'); return { get kind() { log.push('kind'); return 'user' as const } } },
      get ignored() { log.push('ignored'); return 1 },
      toJSON: ignored,
    }
    const request = { ...input, options: { ...input.options, messages: [message] } }
    const { defaultDialect, serialize } = api.openAiChatCompletionsProtocol
    const direct = Reflect.get(serialize, Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body')) as
      ((request: typeof input, dialect: typeof defaultDialect) => string) | undefined
    const bytes = body && direct ? direct(request, defaultDialect)
      : JSON.stringify(api.serializeChatCompletionsRequest(request, defaultDialect))
    return { bytes, log }
  }
  const expected = observe(baselineChat, false)
  assert(!expected.log.includes('toJSON') && !expected.log.includes('ignored'))
  assert.deepEqual(observe(chat, false), expected)
  assert.deepEqual(observe(chat, true), expected)
}

async function workloads(backend: Backend, trace = false) {
  const checkBackend = backend === 'ts' ? undefined : await install(backend, trace)
  const [chat, http, core, provider, embedding, agent] = await Promise.all([
    dist<Chat>(backend, chatPackage, 'index.js'),
    dist<Http>(backend, 'provider-http', 'index.js'),
    dist<Core>(backend, 'core', 'index.js'),
    dist<Provider>(backend, 'core', 'provider.js'),
    dist<Embedding>(backend, 'core', 'embedding.js'),
    dist<Agent>(backend, 'core', 'agent.js'),
  ])
  checkBackend?.()
  if (!trace && backend !== 'ts') await checkMessageReads(chat, core)
  const httpSession = httpSessionFixture(core, agent, http, chat)
  class OfflineEmbeddings extends embedding.EmbeddingAdapter {
    readonly batches: number[][] = []
    override async embedBatch(batch: Parameters<InstanceType<Embedding['EmbeddingAdapter']>['embedBatch']>[0]) {
      this.batches.push(batch.items.map(item => item.index))
      return {
        vectors: batch.items.map(item => ({ index: item.index, values: Array.from({ length: 32 }, (_, dimension) =>
          ((item.index + dimension) % 127) / 128) })).reverse(),
        usage: { inputTokens: batch.items.length * 72, totalTokens: batch.items.length * 72 },
      }
    }
  }
  const adapter = new OfflineEmbeddings()
  const runtime = await core.createAgentRuntime({ providers: [provider.defineEmbeddingProviderPlugin({
    id: 'offline-embeddings', displayName: 'Offline embeddings', routes: ['offline'],
    setup(registrar) {
      registrar.registerEmbeddingAdapter(adapter)
      return undefined
    },
  })] })
  const model = runtime.embeddingModel({
    provider: 'offline', model: 'offline-embedding', dimensions: 32, concurrency: 1,
    batchLimits: { maxItems: 64, maxBytes: 18_000 },
  })
  const selected = ['typical', 'stress'].flatMap((size, stress): Workload[] => {
    const bytes = streamInput(stress ? 6000 : 1200)
    const [messages, tools] = stress ? requestStress : requestTypical
    const request = requestInput(core, messages, tools)
    function requestCase(asBody: boolean, cache: string): Workload {
      let current = request
      const { serialize, defaultDialect } = chat.openAiChatCompletionsProtocol
      let dialect = defaultDialect
      let iteration = 0
      function prepare() {
        const fresh = requestInput(core, messages, tools, String(++iteration).padStart(6, '0'))
        current = { ...fresh, options: { ...fresh.options,
          tools: freezePlain(fresh.options.tools) as NonNullable<typeof fresh.options.tools> } }
        dialect = Object.freeze({ ...defaultDialect, sampling: iteration % 2 === 1 })
      }
      if (cache === 'frozen') prepare()
      const name = ['request', asBody && 'body', cache !== 'mutable' && cache, size].filter(Boolean).join('-')
      return { name, ...(cache === 'cold' && { prepare }), run() {
        if (!asBody) return chat.serializeChatCompletionsRequest(current, dialect)
        if (backend === 'ts') return JSON.stringify(chat.serializeChatCompletionsRequest(current, dialect))
        const body = Object.getOwnPropertyDescriptor(serialize,
          Symbol.for('@alvin0/ai-agent-sdk/provider-http-serialize-body'))?.value as
          ((input: typeof request, dialect: typeof defaultDialect) => string) | undefined
        assert.equal(typeof body, 'function', 'Missing production body serializer')
        return body!(current, dialect)
      } }
    }
    const turnInputs = Array.from({ length: 3 }, (_, index) =>
      `Record ${index}. ${'Cross-check the supplied records — Hà Nội 🧪. '.repeat(stress ? 2400 : 320)}`)
    const values = Array.from({ length: stress ? 4096 : 256 }, (_, i) => {
      const text = `Document ${i}. ${'An embedding retrieval corpus contains independently indexed passages. '.repeat(4)}`
      return i % 20 === 0 ? [{ type: 'text' as const, text }, { type: 'text' as const, text: 'Nguồn hồ sơ 🧪' }] : text
    })
    const payload = jsonPayload(!!stress)
    const tool = {
      name: 'search', description: 'Search the corpus.', execute() {},
      parameters: {
        type: 'object',
        properties: Object.fromEntries(Array.from({ length: stress ? 450 : 32 }, (_, i) => [
          `filter_${i}`, { type: 'object', properties: { field: { type: 'string' }, value: { type: 'string' } } },
        ])),
      },
    }
    return [
      { name: `sse-${size}`, async run() {
        let activity = 0
        const events = await collect(streamEvents(http, bytes, () => { activity++ }))
        return { events, activity }
      } },
      { name: `stream-${size}`, async run() {
        let activity = 0
        const chunks = await collect(chat.translateChatCompletionsStream(
          streamEvents(http, bytes, () => { activity++ }), 'Offline', { model: 'gpt-6-luna' }))
        return { chunks, activity }
      } },
      ...[false, true].flatMap(body => ['mutable', 'frozen', 'cold'].map(cache => requestCase(body, cache))),
      { name: `request-session-${size}`, run: () => httpSession(turnInputs) },
      { name: `embedMany-${size}`, async run() {
        adapter.batches.length = 0
        const result = await model.embedMany({ values, purpose: 'retrieval-document' })
        return { result, batches: adapter.batches.slice() }
      } },
      { name: `json-${size}`, run: () => {
        const valid = core.isJsonValue(payload)
        const snapshot = core.detachedFrozen(payload)
        return { valid, snapshot, frozen: Object.isFrozen(snapshot) }
      } },
      { name: `bounded-json-${size}`, run: () => {
        const snapshot = core.defineTool(tool).parameters
        return { snapshot, frozen: Object.isFrozen(snapshot), nullPrototype: Object.getPrototypeOf(snapshot) === null }
      } },
    ]
  }).filter(workload => filter === undefined || workload.name.includes(filter))
  return { selected, adapter, close: () => runtime.close() }
}

function quantile(samples: number[], fraction: number) {
  const index = (samples.length - 1) * fraction
  const lower = samples[Math.floor(index)]!
  const upper = samples[Math.ceil(index)]!
  return lower + (upper - lower) * (index % 1)
}

// Each backend needs an isolated module cache and runtime registration. Use
// one process with three isolates and hand over only between complete samples.
// Atomics.wait blocks synchronously and never pumps the worker's event loop.
interface Lane { turn: Int32Array; index: number; count: number }
const lane = workerData as Lane | null

export function beginSample() {
  if (!lane?.turn) return
  for (;;) {
    const current = Atomics.load(lane.turn, 0)
    if (current === lane.index) return
    Atomics.wait(lane.turn, 0, current)
  }
}

export function endSample() {
  if (!lane?.turn) return
  Atomics.store(lane.turn, 0, (lane.index + 1) % lane.count)
  Atomics.notify(lane.turn, 0)
}

export async function runLanes(entry: string, plans: readonly { argv: string[]; flags: string[] }[]) {
  // CPU profiling is a diagnostic mode with per-process flags.
  if (plans.some(plan => plan.flags.includes('--cpu-prof'))) {
    for (const { flags, argv } of plans) {
      const worker = spawnSync(process.execPath, [...flags, fileURLToPath(entry), ...argv],
        { cwd: workspace, stdio: 'inherit' })
      if (worker.error) throw worker.error
      assert.equal(worker.status, 0, argv.join(' '))
    }
    return
  }
  const turn = new Int32Array(new SharedArrayBuffer(Int32Array.BYTES_PER_ELEMENT))
  const workers: Worker[] = []
  try {
    await Promise.all(plans.map(({ argv, flags }, index) => new Promise<void>((done, fail) => {
      const worker = new Worker(new URL(entry), {
        argv, execArgv: flags, workerData: { turn, index, count: plans.length },
      })
      workers.push(worker)
      worker.once('error', fail)
      worker.once('exit', code => code === 0 ? done() : fail(new Error(argv.join(' ') + ' exited ' + code)))
    })))
  } catch (error) {
    await Promise.all(workers.map(worker => worker.terminate()))
    throw error
  }
}

async function measure(workload: Workload) {
  const series: unknown[] = []
  beginSample()
  workload.prepare?.()
  const expected = await workload.run()
  endSample()
  for (let i = 0; i < warmup; i++) {
    beginSample()
    workload.prepare?.()
    await workload.run()
    endSample()
  }
  const samples: number[] = []
  let actual: unknown
  for (let i = 0; i < requestedIterations; i++) {
    beginSample()
    workload.prepare?.()
    const start = performance.now()
    actual = await workload.run()
    samples.push(performance.now() - start)
    if (workload.prepare) series.push(actual)
    endSample()
  }
  if (!workload.prepare) assert.deepEqual(actual, expected, `${workload.name} output changed during measurement`)
  samples.sort((left, right) => left - right)
  const medianMs = quantile(samples, 0.5)
  return { expected: workload.prepare ? series : expected, medianMs, p10Ms: quantile(samples, 0.1), p90Ms: quantile(samples, 0.9),
    opsPerSecond: 1000 / medianMs }
}

type Measure = Awaited<ReturnType<typeof measure>>

// Historical chatProject binding control only. This measures the older text-slot
// transport on plain data. Neither timed SDK lane uses this control.
function projectPacket(
  request: Parameters<Chat['serializeChatCompletionsRequest']>[0],
  dialect: Parameters<Chat['serializeChatCompletionsRequest']>[1],
  project: (input: string, settings: string) => string,
) {
  const messages: Message[] = []
  const texts: string[] = []
  const textSlots: unknown[] = []
  for (const [position, message] of request.options.messages.entries()) {
    const block = message.content[0]
    if (message.content.length === 1 && block?.type === 'text' && block.text &&
      (message.role === 'user' || message.role === 'assistant')) {
      texts.push(block.text)
      textSlots.push([position, message.role, message.source?.kind])
    } else messages.push(message)
  }
  const input = JSON.stringify({ options: { ...request.options, messages }, maxTokens: request.maxTokens, textSlots })
  const result = JSON.parse(project(input, JSON.stringify(dialect))) as { messages: { content: unknown }[] }
  for (const message of result.messages) {
    if (typeof message.content === 'number') message.content = texts[message.content]
  }
  return result
}

async function requestPhases(backend: Exclude<Backend, 'ts'>, size = 'stress') {
  assert(size === 'typical' || size === 'stress')
  const verifyBackend = await install(backend, false)
  const core = await dist<Core>(backend, 'core', 'index.js')
  const chat = await dist<Chat>(backend, chatPackage, 'index.js')
  const wire = await dist<typeof import('../../packages/protocol-openai-chat-completions/src/internal/rust-runtime.ts')>(
    backend, chatPackage, 'internal/rust-runtime/index.js')
  const { slotPacket } = await import(
    '../../packages/protocol-openai-chat-completions/src/internal/packet.ts')
  const serialize = wire.requireWireRuntime().chatSerialize
  const project = wire.requireWireRuntime().chatProject
  assert(project)
  let compactInput = ''
  let compactOutput = ''
  const [turns, tools] = size === 'typical' ? requestTypical : requestStress
  const request = requestInput(core, turns, tools)
  const dialect = chat.openAiChatCompletionsProtocol.defaultDialect
  const expected = JSON.stringify(chat.serializeChatCompletionsRequest(request, dialect))
  const packet = JSON.stringify({ options: request.options, maxTokens: request.maxTokens })
  const encodedBody = Buffer.from(expected)
  const messages = request.options.messages
  const catalog = request.options.tools
  const inputLength = Buffer.byteLength(packet)
  const utf8 = new TextEncoder()
  const decoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true })
  const destination = new Uint8Array(inputLength)
  const probePath = process.env.P2_NAPI_CONVERSION_PROBE
  const probe = backend === 'native' && probePath ? createRequire(import.meta.url)(probePath) as
    ((input: string | Buffer) => string | number) : undefined
  const names = ['stringify', 'binding', 'parse', 'httpStringify', 'messages', 'catalog', 'utf8In', 'utf8Out',
    'projectPack', 'projectBinding', 'projectRestore', 'compactIn', 'compactOut',
    'objectPack', 'objectBinding', 'objectRestore', 'bodyPack', 'bodyBinding', 'bodyRestore',
    'coldObjectPack', 'coldObjectBinding', 'coldObjectRestore', 'coldBodyPack', 'coldBodyBinding', 'coldBodyRestore'] as const
  const samples = Object.fromEntries(names.map(name => [name, [] as number[]])) as Record<typeof names[number], number[]>
  const runtime = wire.requireWireRuntime()
  const Plan = runtime.ChatSlotPlan
  assert(Plan)
  let entry = 0
  let exit = 0
  let headerLength = 0
  let observed: Uint8Array | string = ''
  const timed: typeof runtime = {
    ...runtime,
    ...(runtime.chatSlots && {
      chatSlots(header: string, settings: string, tags: string, output: number) {
        if (header) headerLength = header.length
        entry = performance.now()
        const result = runtime.chatSlots!(header, settings, tags, output)
        exit = performance.now()
        return result
      },
    }),
    ChatSlotPlan: class {
      readonly value: InstanceType<NonNullable<typeof Plan>>
      readonly literals?: () => string
      readonly bodyText?: (tags: string, text: string) => string
      constructor(header: string, settings: string) {
        headerLength = header.length
        const value = this.value = new Plan!(header, settings)
        if (value.literals) this.literals = () => value.literals!()
        if (value.bodyText) this.bodyText = (tags, text) => {
          observed = text
          entry = performance.now()
          const result = value.bodyText!(tags, text)
          exit = performance.now()
          return result
        }
      }
      envelope() { return this.value.envelope() }
      operations(tags: string) {
        entry = performance.now()
        const result = this.value.operations(tags)
        exit = performance.now()
        return result
      }
      body(tags: string, bytes: Uint8Array) {
        observed = bytes
        entry = performance.now()
        const result = this.value.body!(tags, bytes)
        exit = performance.now()
        return result
      }
    },
  }
  for (let index = 0; index < warmup + requestedIterations; index++) {
    const start = performance.now()
    const input = JSON.stringify({ options: request.options, maxTokens: request.maxTokens })
    const settings = JSON.stringify(dialect)
    const encoded = performance.now()
    const body = serialize(input, settings)
    const crossed = performance.now()
    const object = JSON.parse(body) as unknown
    const parsed = performance.now()
    const sent = JSON.stringify(object)
    const finished = performance.now()
    assert.equal(sent, expected)
    let entered = 0
    let returned = 0
    const projecting = performance.now()
    const projected = projectPacket(request, dialect, (input, settings) => {
      compactInput = input
      entered = performance.now()
      compactOutput = project(input, settings)
      returned = performance.now()
      return compactOutput
    })
    const restored = performance.now()
    assert.equal(JSON.stringify(projected), expected)
    for (const kind of ['object', 'body'] as const) {
      const begin = performance.now()
      const result = kind === 'object'
        ? slotPacket(request, dialect, timed, false)
        : slotPacket(request, dialect, timed, true)
      const end = performance.now()
      assert(entry >= begin && exit <= end)
      assert.equal(kind === 'object' ? JSON.stringify(result) : result, expected)
      if (index >= warmup) {
        samples[`${kind}Pack`].push(entry - begin)
        samples[`${kind}Binding`].push(exit - entry)
        samples[`${kind}Restore`].push(end - exit)
      }
    }
    const fresh = requestInput(core, turns, tools, String(index + 1).padStart(6, '0'))
    const cold = { ...fresh, options: { ...fresh.options,
      tools: freezePlain(fresh.options.tools) as NonNullable<typeof fresh.options.tools> } }
    const flags = Object.freeze({ ...dialect, sampling: index % 2 === 1 })
    const reference = serialize(JSON.stringify({ options: cold.options, maxTokens: cold.maxTokens }), JSON.stringify(flags))
    for (const kind of ['coldObject', 'coldBody'] as const) {
      const begin = performance.now()
      const result = kind === 'coldObject' ? slotPacket(cold, flags, timed, false) : slotPacket(cold, flags, timed, true)
      const end = performance.now()
      assert(entry >= begin && exit <= end)
      assert.equal(kind === 'coldObject' ? JSON.stringify(result) : result, reference)
      if (index >= warmup) {
        samples[`${kind}Pack`].push(entry - begin)
        samples[`${kind}Binding`].push(exit - entry)
        samples[`${kind}Restore`].push(end - exit)
      }
    }
    if (index < warmup) continue
    samples.projectPack.push(entered - projecting)
    samples.projectBinding.push(returned - entered)
    samples.projectRestore.push(restored - returned)
    samples.stringify.push(encoded - start)
    samples.binding.push(crossed - encoded)
    samples.parse.push(parsed - crossed)
    samples.httpStringify.push(finished - parsed)
    // Controls run outside the request and the A/B loop. Measure isolated
    // components on the same strings, never subtract medians to infer CPU time.
    const begin = performance.now()
    const history = JSON.stringify(messages)
    const historyEnd = performance.now()
    const schemas = JSON.stringify(catalog)
    const schemaEnd = performance.now()
    const bytes = probe ? probe(input) : utf8.encodeInto(input, destination).written
    const inputEnd = performance.now()
    const output = probe ? probe(encodedBody) : decoder.decode(encodedBody)
    const outputEnd = performance.now()
    assert.equal(bytes, inputLength)
    assert.equal(output, expected)
    assert.ok(history && schemas)
    samples.messages.push(historyEnd - begin)
    samples.catalog.push(schemaEnd - historyEnd)
    samples.utf8In.push(inputEnd - schemaEnd)
    samples.utf8Out.push(outputEnd - inputEnd)
    const projectedBytes = Buffer.from(compactOutput)
    const compactStart = performance.now()
    const sizeIn = probe ? probe(compactInput) : utf8.encodeInto(compactInput, destination).written
    const compactRead = performance.now()
    const decoded = probe ? probe(projectedBytes) : decoder.decode(projectedBytes)
    const compactWrite = performance.now()
    assert.equal(sizeIn, Buffer.byteLength(compactInput))
    assert.equal(decoded, compactOutput)
    samples.compactIn.push(compactRead - compactStart)
    samples.compactOut.push(compactWrite - compactRead)
  }
  const report = Object.fromEntries(Object.entries(samples).map(([name, times]) => {
    times.sort((a, b) => a - b)
    return [name, { medianMs: quantile(times, 0.5), p10Ms: quantile(times, 0.1), p90Ms: quantile(times, 0.9) }]
  }))
  verifyBackend()
  console.log(JSON.stringify({ ...report, conversion: probe ? 'N-API' : 'TextEncoder/TextDecoder',
    slotHeaderCodeUnits: headerLength, payloadBytes: Buffer.byteLength(observed),
    bytes: { compactInput: Buffer.byteLength(compactInput), compactOutput: Buffer.byteLength(compactOutput),
      input: inputLength, output: encodedBody.length, messages: Buffer.byteLength(JSON.stringify(messages)),
      catalog: Buffer.byteLength(JSON.stringify(catalog)), dialect: Buffer.byteLength(JSON.stringify(dialect)) } }))
}

// Controls visit only the known plain data in this offline fixture. No
// admission, cycle checks, aliases, non-JSON types or fallback processing.
function descriptors(input: object): number {
  let count = 0
  const stack = [input]
  while (stack.length) {
    const current = stack.pop()!
    for (const name of Reflect.ownKeys(current)) {
      const value: unknown = Object.getOwnPropertyDescriptor(current, name)!.value
      count++
      if (typeof value === 'object' && value !== null) stack.push(value)
    }
  }
  return count
}

function freezePlain(input: unknown): unknown {
  if (input === null || typeof input !== 'object') return input
  if (Array.isArray(input)) return Object.freeze(input.map(freezePlain))
  const source = input as Record<string, unknown>
  const copy: Record<string, unknown> = {}
  for (const key of Object.keys(source)) copy[key] = freezePlain(source[key])
  return Object.freeze(copy)
}

// Isolate consumer cost without including these diagnostics in A/B results.
// Replay actual baseline values through the same async-generator interface.
async function consumerControls() {
  const { selected, adapter, close } = await workloads('ts')
  const rows: Record<string, unknown> = {}
  async function* replay(items: readonly unknown[]) {
    for (const item of items) yield item
  }
  try {
    for (const { name, run } of selected) {
      if (name.startsWith('json-')) {
        const payload = jsonPayload(name === 'json-stress')
        const reference = await run() as { valid: boolean; snapshot: unknown }
        assert(reference.valid)
        const { expected: count, ...reads } = await measure({ name, run: () => descriptors(payload) })
        const { expected, ...copy } = await measure({ name, run: () => freezePlain(payload) })
        assert.deepEqual(expected, reference.snapshot)
        assert(Object.isFrozen(expected))
        rows[name] = { count, reads, copy }
        continue
      }
      if (name.startsWith('embedMany-')) {
        // Record the actual TS partition outside measurement. The control
        // then calls the same JS adapter with those batches, concurrency one.
        const batches: Parameters<typeof adapter.embedBatch>[0][] = []
        const original = adapter.embedBatch
        adapter.embedBatch = batch => {
          batches.push(batch)
          return original.call(adapter, batch)
        }
        const reference = await run() as { result: { embeddings: number[][] }; batches: number[][] }
        adapter.embedBatch = original
        assert.deepEqual(batches.map(batch => batch.items.map(item => item.index)), reference.batches)
        const { expected, ...stats } = await measure({ name, async run() {
          adapter.batches.length = 0
          const replies = []
          for (const batch of batches) replies.push(await adapter.embedBatch(batch))
          return replies
        } })
        const replies = expected as Awaited<ReturnType<typeof adapter.embedBatch>>[]
        const vectors = replies.flatMap(reply => reply.vectors).sort((a, b) => a.index - b.index)
        assert.deepEqual(vectors.map(vector => vector.values), reference.result.embeddings)
        rows[name] = { count: batches.length, ...stats }
        continue
      }
      if (!/^(sse|stream)-/.test(name)) continue
      const result = await run() as { events?: unknown[]; chunks?: unknown[] }
      const items = result.events ?? result.chunks
      assert(items)
      const { expected, ...stats } = await measure({ name, run: () => collect(replay(items)) })
      assert.deepEqual(expected, items)
      rows[name] = { count: items.length, ...stats }
    }
  } finally {
    await close()
  }
  console.log(JSON.stringify(rows))
}

// Pure host work, outside all scored lanes. Generate straight-line reads
// and literal copies once from the offline fixture's shape. No request
// values are embedded in source. Repeating units keep the generated code
// small enough for ordinary optimization. No SDK runs inside the control.
function literalPlan(example: object, read: boolean, shallowSchema: boolean) {
  const statements: string[] = []
  function project(value: unknown, path: string, name = ''): string {
    if (value === null || typeof value !== 'object') {
      if (read) statements.push(`out[n++]=${path}`)
      return path
    }
    if (shallowSchema && name === 'parameters') {
      if (read) statements.push(`out[n++]=${path}`)
      return `{...${path}}`
    }
    if (Array.isArray(value)) {
      return '[' + value.map((v: unknown, i: number) => project(v, `${path}[${i}]`)).join(',') + ']'
    }
    const keys = Object.keys(value)
    if (read && !keys.length) statements.push(`out[n++]=${path}`)
    return '{' + keys.map(key => {
      const k = JSON.stringify(key)
      assert.notEqual(key, '__proto__')
      return `${k}:${project((value as Record<string, unknown>)[key], path + '[' + k + ']', key)}`
    }).join(',') + '}'
  }
  const literal = project(example, 'x')
  const fn = new Function('x', 'out', 'n', read ? statements.join(';') + ';return n' : 'return ' + literal) as
    (x: object, out: unknown[], n: number) => number | object
  return { fn }
}

function hostPlan(sample: object, read: boolean, shallow: boolean, settingsSample: object) {
  const dialect = literalPlan(settingsSample, true, false).fn
  // Derive all decisions from the fixture before timing. One call per
  // structural unit, with no schema validation or protocol branches.
  const frame = sample as Record<string, unknown>
  const outer = read ? frame.options as Record<string, unknown> : frame
  const messages = outer.messages as object[]
  const tools = outer.tools as object[]
  const shapes = new Map<string, ReturnType<typeof literalPlan>>()
  function compile(value: object) {
    const shape = JSON.stringify(value, (_k, v: unknown) => typeof v === 'object' ? v : typeof v)
    let plan = shapes.get(shape)
    if (!plan) {
      plan = literalPlan(value, read, shallow)
      shapes.set(shape, plan)
    }
    return plan.fn
  }
  const readers = messages.map(compile)
  const tool = compile(tools[0]!)
  const scratch: unknown[] = []
  if (read) {
    return (source: object, settings: object) => {
      const packet = source as Record<string, unknown>
      const input = packet.options as Record<string, unknown>
      const history = input.messages as object[]
      const catalog = input.tools as object[]
      scratch[0] = input.model
      scratch[1] = input.system
      scratch[2] = packet.maxTokens
      let n = dialect(settings, scratch, 3) as number
      for (let i = 0; i < readers.length; i++) n = readers[i]!(history[i]!, scratch, n) as number
      for (let i = 0; i < catalog.length; i++) n = tool(catalog[i]!, scratch, n) as number
      return n
    }
  }
  return (source: object, _settings: object) => {
    const input = source as Record<string, unknown>
    const history = input.messages as object[]
    const catalog = input.tools as object[]
    const rows = new Array<object>(history.length)
    const definitions = new Array<object>(catalog.length)
    for (let i = 0; i < rows.length; i++) rows[i] = readers[i]!(history[i]!, scratch, 0) as object
    for (let i = 0; i < definitions.length; i++) definitions[i] = tool(catalog[i]!, scratch, 0) as object
    return { model: input.model, messages: rows, stream: input.stream,
      stream_options: { ...(input.stream_options as object) }, max_tokens: input.max_tokens, tools: definitions }
  }
}

// Known history shapes, no role decisions or output construction. Measure
// only own-data reads used to avoid invoking a getter on a fallback path.
function historyReads(sample: Parameters<Chat['serializeChatCompletionsRequest']>[0]) {
  const read = (object: object, key: string) => Object.getOwnPropertyDescriptor(object, key)!.value as object
  const operations = sample.options.messages.map(({ content }) => {
    const first = content[0]!
    if (first.type === 'text') return (block: object, _blocks: object) => read(block, 'text')
    if (first.type === 'tool-result') return (block: object, _blocks: object) => {
      read(block, 'toolCallId')
      const part = read(read(block, 'content'), '0')
      read(part, 'type')
      return read(part, 'text')
    }
    return (_block: object, blocks: object) => {
      const call = read(blocks, '1')
      read(call, 'type')
      read(call, 'id')
      read(call, 'name')
      return read(call, 'arguments')
    }
  })
  const keys = operations.map((_, index) => String(index))
  const values: unknown[] = []
  return (request: typeof sample) => {
    const history = request.options.messages
    for (let i = 0; i < operations.length; i++) {
      const message = read(history, keys[i]!)
      read(message, 'role')
      const blocks = read(message, 'content')
      const first = read(blocks, '0')
      read(first, 'type')
      values[i] = operations[i]!(first, blocks)
    }
    return values
  }
}

async function requestHostControls() {
  const core = await dist<Core>('ts', 'core', 'index.js')
  const chat = await dist<Chat>('ts', chatPackage, 'index.js')
  const { defaultDialect } = chat.openAiChatCompletionsProtocol
  const report: Record<string, unknown> = {}
  for (const [size, [turns, count]] of [['typical', requestTypical], ['stress', requestStress]] as const) {
    const fresh = (i: number) => {
      const value = requestInput(core, turns, count, String(i).padStart(6, '0'))
      return { ...value, options: { ...value.options,
        tools: freezePlain(value.options.tools) as NonNullable<typeof value.options.tools> } }
    }
    const sample = fresh(0)
    const expected = chat.serializeChatCompletionsRequest(sample, defaultDialect)
    const descriptors = historyReads(sample)
    const read = hostPlan(sample, true, false, defaultDialect)
    const copy = hostPlan(expected, false, false, defaultDialect)
    const readShallow = hostPlan(sample, true, true, defaultDialect)
    const copyShallow = hostPlan(expected, false, true, defaultDialect)
    const names = ['read', 'build', 'combined', 'shallowRead', 'shallowBuild', 'shallowCombined',
      'stringifyInput', 'stringifyOutput', 'tsObject', 'tsBody', 'historyDescriptors'] as const
    const samples = Object.fromEntries(names.map(key => [key, [] as number[]])) as Record<typeof names[number], number[]>
    for (let i = 1; i <= 141; i++) {
      const request = fresh(i)
      const settings = Object.freeze({ ...defaultDialect, sampling: i % 2 === 1 })
      const reference = chat.serializeChatCompletionsRequest(request, settings)
      const a = performance.now()
      const fields = read(request, settings)
      const b = performance.now()
      const built = copy(reference, settings)
      const c = performance.now()
      const shallowFields = readShallow(request, settings)
      const d = performance.now()
      const minimal = copyShallow(reference, settings)
      const e = performance.now()
      const input = JSON.stringify({ options: request.options, maxTokens: request.maxTokens })
      const f = performance.now()
      const output = JSON.stringify(built)
      const g = performance.now()
      const actual = chat.serializeChatCompletionsRequest(request, settings)
      const h = performance.now()
      const body = JSON.stringify(actual)
      const j = performance.now()
      const captured = descriptors(request)
      const k = performance.now()
      assert(captured.every(value => typeof value === 'string'))
      assert(Number(fields) > Number(shallowFields) && Number(shallowFields) > turns)
      assert(input.length > 0)
      assert.notEqual(built, reference)
      assert.notEqual(minimal, reference)
      assert.equal(output, JSON.stringify(reference))
      assert.equal(JSON.stringify(minimal), output)
      assert.equal(body, output)
      if (i <= 40) continue
      const values = [b - a, c - b, c - a, d - c, e - d, e - c, f - e, g - f, h - g, j - g, k - j]
      for (const [index, name] of names.entries()) samples[name].push(values[index]!)
    }
    report[size] = Object.fromEntries(names.map(name => {
      const times = samples[name].sort((a, b) => a - b)
      return [name, [0.5, 0.1, 0.9].map(q => quantile(times, q))]
    }))
  }
  console.log(JSON.stringify(report))
}

// Isolated diagnostic worker. The scored A/B lanes never install these hooks.
// Profile timestamps use the same monotonic microsecond clock as V8 on Linux.
export async function steadyProfile(run: () => unknown, prepare?: () => void) {
  const tick = () => Number(process.hrtime.bigint() / 1000n)
  const nativeFrames = process.argv[2] === '--native-frames'
  const iterations = nativeFrames ? Number(process.env.SDK_PROFILE_ITERATIONS ?? 2000) : 2000
  assert(Number.isSafeInteger(iterations) && iterations >= 100)
  let output: unknown
  for (let i = 0; i < 50; i++) {
    prepare?.()
    output = await run()
  }
  const expected = output
  const ranges: number[] = []
  const start = tick()
  for (let i = 0; i < iterations; i++) {
    if (prepare) {
      prepare()
      ranges.push(tick())
    }
    output = await run()
    if (prepare) ranges.push(tick())
  }
  const end = tick()
  if (!prepare) assert.deepEqual(output, expected)
  const fingerprint = (await import('node:crypto')).createHash('sha256').update(JSON.stringify(output)).digest('hex')

  // perf uses the monotonic clock. Limit attribution to the main thread
  // and exclude process setup, fixture generation and the output digest.
  if (nativeFrames) {
    console.log(JSON.stringify({ pid: process.pid, start, end, iterations, ranges, fingerprint }))
    return
  }

  // Count reaction jobs separately from CPU samples. Native await does not
  // call Promise.prototype.then. Count visible then registrations separately.
  const original = Promise.prototype.then
  const samples = []
  try {
    let thenCalls = 0
    Promise.prototype.then = new Proxy(original, { apply(target, receiver, args) {
      thenCalls++
      return Reflect.apply(target, receiver, args)
    } })
    for (let i = 0; i < 7; i++) {
      prepare?.()
      thenCalls = 0
      const { counters } = await diagnose(run)
      samples.push({ promises: counters.asyncInit.PROMISE ?? 0, reactions: counters.asyncBefore.PROMISE ?? 0,
        microtasks: counters.asyncBefore.Microtask ?? 0, thenCalls })
    }
  } finally { Promise.prototype.then = original }
  console.log(JSON.stringify({ start, end, iterations, ranges, fingerprint, samples }))
}

const [mode, backend] = process.argv.slice(2)
if (import.meta.main) mkdirSync(output, { recursive: true })
if (!import.meta.main) {
  // The companion runner imports the same sample scheduler.
} else if (mode === '--request-host-controls') {
  await requestHostControls()
} else if (mode === '--consumer-controls') {
  await consumerControls()
} else if (mode === '--request-phases') {
  assert(backend === 'native' || backend === 'wasm')
  await requestPhases(backend, process.argv[4])
} else if (mode === '--request-fixture') {
  const core = await dist<Core>('ts', 'core', 'index.js')
  const chat = await dist<Chat>('ts', chatPackage, 'index.js')
  const [turns, tools] = process.argv[3] === 'typical' ? requestTypical : requestStress
  const request = requestInput(core, turns, tools)
  let input = JSON.stringify({ options: request.options, maxTokens: request.maxTokens })
  if (process.argv[4] === 'slots') {
    const { slotPacket } = await import('../../packages/protocol-openai-chat-completions/src/internal/packet.ts')
    const addon = createRequire(import.meta.url)(resolve(workspace, 'rust/npm', nativePlatform().suffix, 'sdk.node')) as
      import('../../packages/protocol-openai-chat-completions/src/internal/rust-runtime.ts').WireRuntime
    const Plan = addon.ChatSlotPlan
    assert(Plan)
    const dialect = chat.openAiChatCompletionsProtocol.defaultDialect
    const result = slotPacket(request, dialect, {
      ...addon,
      ChatSlotPlan: class {
        readonly value: InstanceType<NonNullable<typeof Plan>>
        constructor(header: string, settings: string) {
          input = header
          this.value = new Plan!(header, settings)
        }
        operations(tags: string) { return this.value.operations(tags) }
        envelope() { return this.value.envelope() }
        body(tags: string, payload: Uint8Array) {
          writeFileSync(resolve(output, 'chat-profile-tags'), tags)
          writeFileSync(resolve(output, 'chat-profile-strings.json'), payload)
          return this.value.body!(tags, payload)
        }
      },
    }, true)
    assert.equal(result, JSON.stringify(chat.serializeChatCompletionsRequest(request, dialect)))
  }
  if (process.argv[4] === 'compact') {
    const addon = createRequire(import.meta.url)(resolve(workspace, 'rust/npm', nativePlatform().suffix, 'sdk.node'))
    let captured = false
    const dialect = chat.openAiChatCompletionsProtocol.defaultDialect
    const projected = projectPacket(request, dialect, (encoded, settings) => {
      input = encoded
      captured = true
      return addon.chatProject(encoded, settings) as string
    })
    assert(captured, 'Missing compact request')
    assert.equal(JSON.stringify(projected), JSON.stringify(chat.serializeChatCompletionsRequest(request, dialect)))
  }
  writeFileSync(resolve(output, 'chat-profile-request.json'), input)
  writeFileSync(resolve(output, 'chat-profile-dialect.json'), JSON.stringify(chat.openAiChatCompletionsProtocol.defaultDialect))
} else if (mode === '--diagnose-child') {
  assert(backends.includes(backend as Backend))
  const restore = installHostProbes()
  try {
    const { selected, close } = await workloads(backend as Backend, true)
    try {
      assert(selected.length, `No workloads match ${filter}`)
      const rows: Record<string, Omit<Awaited<ReturnType<typeof diagnose>>, 'output'>> = {}
      for (const workload of selected) {
        workload.prepare?.()
        if (!workload.prepare && /^request-(?!session)/.test(workload.name)) await workload.run()
        const { output: _output, ...metrics } = await diagnose(workload.run)
        rows[workload.name] = metrics
      }
      console.log(JSON.stringify(rows))
    } finally {
      await close()
    }
  } finally {
    restore()
  }
} else if (mode === '--steady' || mode === '--native-frames') {
  assert(backends.includes(backend as Backend))
  const { selected, close } = await workloads(backend as Backend, mode === '--steady')
  try {
    const job = selected.find(item => item.name === process.argv[4])
    assert(job)
    await steadyProfile(job.run, job.prepare)
  } finally { await close() }
} else if (mode === '--worker') {
  assert(backends.includes(backend as Backend))
  const { selected, close } = await workloads(backend as Backend)
  try {
    assert(selected.length, `No workloads match ${filter}`)
    const rows: Record<string, Measure> = {}
    for (const workload of selected) rows[workload.name] = await measure(workload)
    writeFileSync(resolve(output, `p2-wire-${backend}.v8`), serialize(rows))
  } finally {
    await close()
  }
} else {
  assert.equal(mode, undefined, 'Expected no arguments, --worker, or --diagnose-child <ts|native|wasm>')
  await runLanes(import.meta.url, backends.map(backend => {
    const flags = backend === 'wasm' ? ['--no-addons', '--conditions=browser'] : []
    if (profile !== undefined) {
      flags.push('--cpu-prof', `--cpu-prof-dir=${output}`, `--cpu-prof-name=${profile}-${backend}.cpuprofile`)
    }
    return { flags, argv: ['--worker', backend] }
  }))
  const results = Object.fromEntries(backends.map(backend => {
    return [backend, deserialize(readFileSync(resolve(output, `p2-wire-${backend}.v8`))) as Record<string, Measure>]
  }))
  const report = Object.fromEntries(Object.entries(results.ts!).map(([name, reference]) => {
    const stats = Object.fromEntries(backends.map(backend => {
      const { expected, ...stats } = results[backend]![name]!
      assert.deepEqual(expected, reference.expected, `${name} ${backend} vs TypeScript`)
      if (name.startsWith('request-') || name.startsWith('embedMany-')) assert.equal(JSON.stringify(expected), JSON.stringify(reference.expected))
      return [backend, { ...stats, speedup: reference.medianMs / stats.medianMs }]
    }))
    return [name, stats]
  }))
  writeFileSync(resolve(output, 'p2-wire.json'), JSON.stringify({
    baseline, node: process.version, warmup, iterations: requestedIterations, workloads: report,
  }, null, 2) + '\n')
  console.table(Object.entries(report).flatMap(([workload, stats]) => backends.map(backend => {
    const row = stats[backend]!
    return { workload, backend, 'median ms': row.medianMs.toFixed(3), 'p10 ms': row.p10Ms.toFixed(3),
      'p90 ms': row.p90Ms.toFixed(3), 'ops/s': row.opsPerSecond.toFixed(1), speedup: row.speedup.toFixed(2) }
  })))
}
