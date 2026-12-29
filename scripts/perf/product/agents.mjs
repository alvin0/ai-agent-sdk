import assert from 'node:assert/strict'
import { setImmediate as tick } from 'node:timers/promises'

export const model = 'gpt-6-luna'
const config = { provider: 'fixture', model }
const deltas = 600

function lookup(sdk, receipts) {
  return sdk.defineTool({
    name: 'lookup', description: 'Look up a record',
    parameters: { type: 'object', properties: { q: { type: 'string' } }, required: ['q'] },
    async execute({ q }) {
      receipts.push(q)
      return { record: q }
    },
  })
}

async function* answer(text, count, clock) {
  yield { type: 'block-start', index: 0, blockType: 'text' }
  for (let i = 0; i < count; i++) {
    if (count > 1) {
      const start = performance.now()
      await tick()
      clock.mockMs += performance.now() - start
    }
    yield { type: 'text-delta', index: 0, text }
  }
  yield { type: 'block-end', index: 0, block: { type: 'text', text: text.repeat(count) } }
}

function registryFor(sdk, shape, clock) {
  const { steps = 0, calls = 0, count = 1 } = shape
  class Adapter extends sdk.ModelAdapter {
    async resolveModel(provider, id) {
      return { provider, id, name: id, context: { contextWindow: 3_000_000 } }
    }
    async *stream({ messages, system }) {
      const step = messages.filter(message => message.role === 'assistant').length
      if (step < steps) {
        for (let i = 0; i < calls; i++) {
          const id = 'call-' + step + '-' + i
          const block = { type: 'tool-call', id, name: 'lookup', arguments: JSON.stringify({ q: id }) }
          yield { type: 'block-end', index: i, block }
        }
      } else {
        const worker = /You are managed worker '([^']+)'/.exec(system)?.[1]
        yield* answer(worker ?? 'word ', count, clock)
      }
      yield { type: 'usage', usage: { inputTokens: 5, outputTokens: 2 } }
      yield { type: 'finish', reason: { kind: step < steps ? 'tool-calls' : 'stop' } }
    }
  }
  const registry = new sdk.ModelRegistry()
  registry.registerAdapter([config.provider], new Adapter())
  return registry
}

export function reply({ text, outcome }) {
  assert.equal(outcome.reason.kind, 'completed')
  const { traceId, ...result } = outcome
  return { text, outcome: result }
}

async function stream(session, mode) {
  const events = []
  function listen(event) {
    events.push([event.type, event.index, event.text])
  }
  let response
  if (mode === 'reader') {
    const run = session.stream('hi')
    for await (const event of run) listen(event)
    response = await run.result
  } else {
    response = await session.run('hi', { onEvent: listen })
  }
  assert.equal(events.filter(([type]) => type === 'text-delta').length, deltas)
  return { ...reply(response), events }
}

function observe(events, sdk) {
  const exporter = {
    id: 'sink',
    async export(batch) {
      for (const event of batch.events) events.push([event.name, event.phase, event.priority])
      return { batchId: batch.batchId, accepted: true, retryable: false }
    },
  }
  return sdk.createObservability({
    exporters: [{ requirement: 'best-effort', boundary: 'none', exporter }], redactors: [],
  })
}

function agentFixture(sdk, shape) {
  const clock = { mockMs: 0 }
  const receipts = []
  const tool = lookup(sdk, receipts)
  const registry = registryFor(sdk, shape, clock)
  const agent = sdk.defineAgent({ id: 'agent', ...config, instructions: 'Read.', tools: [tool] })
  return { agent, registry, receipts, clock, tool }
}

function sessionJob(sdk, shape = {}) {
  const { agent, registry, receipts, clock } = agentFixture(sdk, shape)
  async function run(exported) {
    const observation = shape.observe ? observe(exported, sdk) : undefined
    const session = agent.createSession({ registry, observation })
    try {
      if (shape.mode) return await stream(session, shape.mode)
      const response = await session.run('hi')
      shape.onReply?.()
      return reply(response)
    } finally {
      await session.close()
      if (observation) {
        await observation.shutdown()
        assert(exported.length > 0)
        assert.equal(observation.health().exporterFailures, 0)
      }
    }
  }
  return {
    clock,
    async measure() {
      receipts.length = 0
      const exported = []
      const result = await run(exported)
      assert.equal(result.text, 'word '.repeat(shape.count ?? 1))
      assert.equal(receipts.length, (shape.steps ?? 0) * (shape.calls ?? 0))
      assert.equal(result.outcome.toolCalls, receipts.length)
      return { result, calls: receipts.slice(), exported }
    },
  }
}

function direct(sdk) {
  const { registry, tool, receipts } = agentFixture(sdk, { steps: 1, calls: 1 })
  return {
    async measure() {
      receipts.length = 0
      const history = new sdk.History()
      history.append({ kind: 'user', message: sdk.createTextMessage('hi') })
      const tools = new sdk.ToolRegistry()
      tools.register(tool)
      const events = []
      let result
      for await (const event of sdk.runAgent({ registry, history, config, tools })) {
        events.push([event.type, event.text, event.result?.value])
        if (event.type === 'agent-end') result = reply(event)
      }
      assert.equal(result.outcome.text, 'word ')
      assert.equal(receipts.length, 1)
      return { result, events, calls: receipts.slice() }
    },
  }
}

export function team(sdk, names) {
  const lead = sdk.defineAgent({ id: 'lead', ...config, instructions: 'Summarize.' })
  const registry = registryFor(sdk, {})
  return {
    async measure() {
      const group = sdk.createManagedAgentTeam({
        registry, lead, delegationMode: 'explicit', maxWorkers: names.length, collaboration: false,
      })
      try {
        await Promise.all(names.map(name => group.spawn({ name, task: 'Read.', context: 'fresh' })))
        const reports = await Promise.all(names.map(name => group.awaitWorker(name)))
        const workers = reports.map(report => [report.succeeded, report.text])
        assert.deepEqual(workers, names.map(name => [true, name]))
        return { workers, lead: reply(await group.run('Summarize.')) }
      } finally {
        await group.dispose()
        await group.team.dispose()
      }
    },
  }
}

function concurrent(sdk) {
  const { agent, registry } = agentFixture(sdk, {})
  async function run() {
    const session = agent.createSession({ registry })
    try {
      return reply(await session.run('hi'))
    } finally {
      await session.close()
    }
  }
  return { measure: () => Promise.all(Array.from({ length: 100 }, run)) }
}

function createSession(sdk) {
  const { agent, registry } = agentFixture(sdk, {})
  return {
    async measure() {
      const session = agent.createSession({ registry })
      try {
        assert(session.conversationId.length > 0)
        return { id: session.definition.id, running: session.isRunning, limits: session.runtimeLimits }
      } finally {
        await session.close()
      }
    },
  }
}

// A forwarding resolver returns the very same metadata, but selects the full
// registry path. Keep the P1 model replies, tool parser and session identical.
async function sessionFixture(sdk, override) {
  const { cases } = await import('../p1-agent-ab.mts')
  if (!override) return cases['agent-3x4'].create({ core: sdk, agent: sdk })
  class Adapter extends sdk.ModelAdapter {
    resolveModel(...args) { return super.resolveModel(...args) }
  }
  return cases['agent-3x4'].create({ core: { ...sdk, ModelAdapter: Adapter }, agent: sdk })
}

export const agents = {
  simple: (sdk, onReply) => sessionJob(sdk, { onReply }),
  'one-tool': sdk => sessionJob(sdk, { steps: 1, calls: 1 }),
  'stream-listener': sdk => sessionJob(sdk, { count: deltas, mode: 'listener' }),
  'stream-reader': sdk => sessionJob(sdk, { count: deltas, mode: 'reader' }),
  'steps-3x4': sdk => sessionJob(sdk, { steps: 3, calls: 4 }),
  'steps-8x12': sdk => sessionJob(sdk, { steps: 8, calls: 12 }),
  // Reuse only the checked fixture. The old runner's loader and timers never run.
  'session-3x4': sdk => sessionFixture(sdk, false),
  'session-3x4-resolver': sdk => sessionFixture(sdk, true),
  observation: sdk => sessionJob(sdk, { steps: 1, calls: 1, observe: true }),
  'create-session': createSession,
  direct,
  'agents-100': concurrent,
  'team-3': sdk => team(sdk, ['alpha', 'beta', 'gamma']),
}
