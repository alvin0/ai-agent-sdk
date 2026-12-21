import assert from 'node:assert/strict'
import { statSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { performance } from 'node:perf_hooks'
import { pathToFileURL } from 'node:url'

const chunkCount = 16
const text = 'x'.repeat(chunkCount)
const toolName = 'benchmark_lookup'
const expectedEvents = 38
const latencyFields = ['turnMs', 'dispatchToCallbackMs', 'callbackMs', 'firstTextMs', 'providerToConsumerMs']

function positiveInteger(value, fallback) {
  const number = value === undefined ? fallback : Number(value)
  assert(Number.isSafeInteger(number) && number > 0, 'Expected a positive integer')
  return number
}

function fixture(core, agent) {
  return function createFixture() {
    const timings = {}
    const registry = new core.ModelRegistry()
    registry.registerAdapter(['benchmark'], new (class extends core.ModelAdapter {
      round = 0

      async * stream(options) {
        if (this.round++ === 0) {
          timings.providerToolCall = performance.now()
          yield { type: 'block-end', index: 0, block: {
            type: 'tool-call', id: core.ToolCallId('call-1'), name: toolName, arguments: '{}',
          } }
          yield { type: 'finish', reason: { kind: 'tool-calls' } }
          return
        }
        const result = options.messages.flatMap(message => message.content).find(block => block.type === 'tool-result')
        assert.equal(result?.toolCallId, 'call-1')
        assert.deepEqual(JSON.parse(result.content[0].text), { answer: 42 })
        timings.providerText = performance.now()
        for (let idx = 0; idx < chunkCount; idx++) yield { type: 'text-delta', index: 0, text: 'x' }
        yield { type: 'block-end', index: 0, block: { type: 'text', text } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    })())
    const tool = agent.defineTool({
      name: toolName, description: 'Read the benchmark fixture.', parameters: { type: 'object' },
      async execute() {
        timings.callbackStart = performance.now()
        await Promise.resolve()
        timings.callbackEnd = performance.now()
        return { answer: 42 }
      },
    })
    const session = agent.defineAgent({
      id: 'benchmark', provider: 'benchmark', model: 'gpt-6-luna', mode: 'basic',
      instructions: 'Read the fixture and respond with its text.', tools: [tool], compaction: false,
    }).createSession({ registry })
    return { session, timings }
  }
}

async function runTurn(createFixture) {
  const { session, timings } = createFixture()
  const start = performance.now()
  let deltas = ''
  let textEvents = 0
  let firstText
  let eventCount = 0
  const handle = session.stream('Read the fixture.')
  for await (const event of handle) {
    eventCount++
    if (event.type === 'text-delta') {
      textEvents++
      firstText ??= performance.now()
      deltas += event.text
    }
  }
  const result = await handle.result
  const end = performance.now()
  assert.equal(deltas, text)
  assert.equal(textEvents, chunkCount)
  assert.equal(eventCount, expectedEvents)
  assert.equal(result.outcome.reason.kind, 'completed')
  assert(timings.callbackStart >= timings.providerToolCall)
  assert(timings.callbackEnd >= timings.callbackStart)
  assert(firstText >= timings.providerText)
  return {
    turnMs: end - start,
    dispatchToCallbackMs: timings.callbackStart - timings.providerToolCall,
    callbackMs: timings.callbackEnd - timings.callbackStart,
    firstTextMs: firstText - start,
    providerToConsumerMs: firstText - timings.providerText,
    eventCount,
  }
}

function distribution(samples) {
  const ordered = samples.toSorted((a, b) => a - b)
  const at = percentile => ordered[Math.ceil(ordered.length * percentile) - 1]
  return { p50: at(0.5), p95: at(0.95) }
}

async function measure(createFixture, turns, concurrency) {
  const measurements = Object.fromEntries(latencyFields.map(field => [field, new Float64Array(turns)]))
  await new Promise(resolve => setImmediate(resolve))
  globalThis.gc()
  const memoryBefore = process.memoryUsage()
  const cpuBefore = process.cpuUsage()
  const start = performance.now()
  for (let count = 0; count < turns; count += concurrency) {
    const width = Math.min(turns - count, concurrency)
    const results = await Promise.all(Array.from({ length: width }, () => runTurn(createFixture)))
    for (const [offset, result] of results.entries()) {
      for (const field of latencyFields) measurements[field][count + offset] = result[field]
    }
  }
  const elapsedMs = performance.now() - start
  const cpu = process.cpuUsage(cpuBefore)
  const maximumRssKiB = process.resourceUsage().maxRSS
  await new Promise(resolve => setImmediate(resolve))
  globalThis.gc()
  const memoryAfter = process.memoryUsage()
  return {
    concurrency, turns, elapsedMs, turnsPerSecond: turns * 1000 / elapsedMs,
    cpuMs: (cpu.user + cpu.system) / 1000,
    maximumRssKiB,
    heapGrowthAfterGcBytes: memoryAfter.heapUsed - memoryBefore.heapUsed,
    rssGrowthAfterGcBytes: memoryAfter.rss - memoryBefore.rss,
    eventsPerTurn: expectedEvents,
    ...Object.fromEntries(latencyFields.map(field => [field, distribution(measurements[field])])),
  }
}

async function main() {
  const [entry, backend, runtime, turnsInput, concurrencyInput, ...artifactPaths] = process.argv.slice(2)
  assert(entry && backend, 'Usage: node --expose-gc scripts/benchmark-rust-runtime.mjs '
    + 'CORE_ENTRY EXPECTED_BACKEND [RUNTIME_MARKER|-] [TURNS] [CONCURRENCY] [ARTIFACT...]')
  assert(globalThis.gc, 'Run with --expose-gc')
  const turns = positiveInteger(turnsInput, 1000)
  const concurrency = positiveInteger(concurrencyInput, 1)
  const corePath = resolve(entry)
  const importStart = performance.now()
  const core = await import(pathToFileURL(corePath))
  const agent = await import(pathToFileURL(resolve(dirname(corePath), 'agent.js')))
  const importMs = performance.now() - importStart
  const createFixture = fixture(core, agent)
  const coldTurn = await runTurn(createFixture)
  const bindingProbe = await probeBinding(runtime, backend, createFixture)
  for (let count = 0; count < 100; count++) await runTurn(createFixture)
  const warm = await measure(createFixture, turns, concurrency)
  const artifacts = Object.fromEntries(artifactPaths.map(path => [path, statSync(path).size]))
  const report = {
    backend, node: process.version, platform: process.platform, arch: process.arch,
    importMs, coldTurn, warm, artifacts, ...bindingProbe,
  }
  process.stdout.write(`${JSON.stringify(report)}\n`)
}

async function probeBinding(runtime, backend, createFixture) {
  if (runtime === undefined || runtime === '-') {
    assert.equal(backend, 'typescript')
    return { bindingCalls: 0, streamBudgetCalls: 0 }
  }
  const module = await import(pathToFileURL(resolve(runtime)))
  assert.equal(module.rustRuntimeBackend() ?? 'typescript', backend, `Expected SDK backend ${backend}`)
  if (backend === 'typescript') return { bindingCalls: 0, streamBudgetCalls: 0 }
  const binding = module.getRustRuntime()
  const engine = binding?.AgentSessionEngine?.prototype
  const events = binding?.RunEventsHandle?.prototype
  if (typeof engine?.startStream === 'function' && typeof events?.take === 'function') {
    return probeOwnedTurn(engine, events, createFixture)
  }
  const prototype = binding?.RustTask?.prototype
  let bindingCalls = 0
  let streamBudgetCalls = 0
  const countEffect = name => {
    if (name === 'requestWorkRound') bindingCalls++
    if (name === 'pumpStream') streamBudgetCalls++
  }
  const inspect = value => {
    const step = typeof value === 'string' ? JSON.parse(value) : value
    for (const op of step.ops ?? []) {
      if (op.kind !== 'call') continue
      countEffect(op.payload.callback)
    }
  }
  const methods = ['poll', 'pollDirect', 'advance', 'advanceOne']
    .filter(name => typeof prototype?.[name] === 'function')
    .map(name => observeMethod(prototype, name, inspect))
  if (typeof prototype?.runOwned === 'function') {
    methods.push(observeMethod(prototype, 'runOwned', () => {}, ([args]) => {
      const [task, host, ...rest] = args
      const observed = {
        ...host,
        call(name, ...payload) {
          countEffect(name)
          return host.call(name, ...payload)
        },
      }
      return [[task, observed, ...rest]]
    }))
  }
  try {
    await runTurn(createFixture)
    assert(bindingCalls > 0 && streamBudgetCalls > 0, 'Benchmark turn did not issue Rust turn and stream effects')
    return { bindingCalls, streamBudgetCalls }
  } finally {
    for (const restore of methods) restore()
  }
}

async function probeOwnedTurn(engine, events, createFixture) {
  let bindingCalls = 0
  let streamBudgetCalls = 0
  const inspect = encoded => {
    const packet = encoded.startsWith('!') ? encoded.slice(1, encoded.indexOf('\n')) : encoded
    const publication = JSON.parse(packet)
    if (publication.events?.length > 0) streamBudgetCalls++
    for (const effect of publication.step.effects) {
      if (effect.kind === 'model') bindingCalls++
    }
  }
  const restores = [
    observeMethod(engine, 'startStream', inspect),
    ...(typeof engine.startAttached === 'function' ? [observeMethod(engine, 'startAttached', inspect)] : []),
    observeMethod(engine, 'resume', inspect),
    ...(typeof engine.resumeTurn === 'function' ? [observeMethod(engine, 'resumeTurn', inspect)] : []),
    observeMethod(events, 'take', output => {
      if (output.startsWith('[') && JSON.parse(output).length > 0) streamBudgetCalls++
    }),
  ]
  try {
    await runTurn(createFixture)
    assert.equal(bindingCalls, 2, 'Benchmark must dispatch both model rounds through Rust')
    assert(streamBudgetCalls > 0, 'Benchmark must receive event batches from Rust')
    return { bindingCalls, streamBudgetCalls }
  } finally {
    for (const restore of restores) restore()
  }
}

function observeMethod(prototype, name, inspect, prepare = args => args) {
  const descriptor = Object.getOwnPropertyDescriptor(prototype, name)
  assert.equal(typeof descriptor?.value, 'function', `Missing Rust method ${name}`)
  Object.defineProperty(prototype, name, { ...descriptor, value(...args) {
    const value = Reflect.apply(descriptor.value, this, prepare(args))
    inspect(value)
    return value
  } })
  return () => Object.defineProperty(prototype, name, descriptor)
}

await main()
