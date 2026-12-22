// Offline fixtures shared by integration smoke and crossing counts.
import assert from 'node:assert/strict'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { cases, canonicalJson, stableOutput } from './p1-agent-ab.mts'

const plans = { ...cases }
for (const wrapped of [false, true]) plans[wrapped ? 'tool-around' : 'tool-dispatch'] = {
  create({ tools, core }) {
    const catalog = new tools.ToolRegistry()
    catalog.register(tools.defineTool({ name: 'read', description: 'Read', parameters: { type: 'object' }, execute: args => args.row }))
    let row = 0
    return {
      async measure() {
        const result = await tools.dispatchToolCall({
          catalog, call: { callId: core.ToolCallId('unique-' + row), toolName: 'read', rawArguments: JSON.stringify({ row: ++row }) },
          position: { turn: 1, step: 1 }, signal: new AbortController().signal,
          ...(wrapped && { interceptors: [{ before: async () => ({ kind: 'allow' }), around: async (_, next) => next() }] }),
        })
        assert.equal(result.value, row)
        return { ok: !result.isError }
      },
      check(output) { assert.equal(output.ok, true) },
    }
  }
}

// Direct dispatch can bypass the agent host entirely. Exercise the actual
// around and before continuations as a separate, explicitly labelled row.
plans['agent-wrapped'] = {
  create({ agent, core }) {
    const tally = { before: 0, around: 0 }
    const interceptors = [{
      name: 'pass',
      before(_, next) { tally.before++; return next() },
      around(_, next) { tally.around++; return next() },
    }]
    const job = cases['agent-3x4'].create({ core, agent: {
      ...agent,
      defineAgent(options) {
        const definition = agent.defineAgent(options)
        return { createSession: input => definition.createSession({ ...input, interceptors }) }
      },
    } })
    return {
      async measure() {
        tally.before = tally.around = 0
        const result = await job.measure()
        assert.deepEqual(tally, { before: 12, around: 12 })
        return result
      },
      check: job.check,
    }
  },
}

// Public History and long streams. A loop that crosses into Rust for every row,
// block or delta stays invisible in the short agent cases above.
const notes = (core, count, blocks) => Array.from({ length: count }, (_, i) => ({
  ...core.createTextMessage('note'), id: 'note-' + i,
  content: Array.from({ length: blocks }, (_, block) => ({ type: 'text', text: 'Finding ' + i + '.' + block })),
}))
plans['append-128'] = {
  create({ agent, core }) {
    const messages = [...notes(core, 112, 1), ...notes(core, 16, 32).map(row => ({ ...row, id: row.id + '-wide' }))]
    return {
      measure() {
        const history = new agent.History()
        for (const message of messages) history.append({ kind: 'user', message })
        return history.messages().length
      },
      check(count) { assert.equal(count, 128) },
    }
  },
}
plans['batch-2048'] = {
  create({ agent, core }) {
    const writes = notes(core, 2048, 1).map(message => ({ event: { kind: 'user', message } }))
    return {
      measure() {
        const history = new agent.History()
        history.appendBatch(writes)
        return agent.History.fromSnapshot(history.snapshot()).messages().length
      },
      check(count) { assert.equal(count, 2048) },
    }
  },
}
plans['stream-2000'] = {
  create({ agent, core }) {
    const registry = new core.ModelRegistry()
    registry.registerAdapter(['local'], new class extends core.ModelAdapter {
      async *stream() {
        for (let i = 0; i < 2000; i++) yield { type: 'text-delta', index: 0, text: 'word ' }
        yield { type: 'block-end', index: 0, block: { type: 'text', text: 'word '.repeat(2000) } }
        yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 2000, totalTokens: 2001 } }
        yield { type: 'finish', reason: { kind: 'stop' } }
      }
    }())
    const definition = agent.defineAgent({ id: 'writer', provider: 'local', model: 'gpt-6-luna',
      mode: 'basic', instructions: 'Write.', compaction: false })
    return {
      async measure() {
        const session = definition.createSession({ registry })
        let deltas = 0
        for await (const event of session.stream('go')) if (event.type === 'text-delta') deltas++
        await session.close()
        return deltas
      },
      check(count) { assert.equal(count, 2000) },
    }
  },
}

async function embedding(sdk, root) {
  const load = key => import(pathToFileURL(resolve(root, "packages/core/dist", key + ".js")).href)
  const { EmbeddingAdapter } = await load('embedding')
  const { defineEmbeddingProviderPlugin } = await load('provider')
  class Adapter extends EmbeddingAdapter {
    async embedBatch({ items }) {
      return { vectors: items.map(({ index, contentParts }) =>
        ({ index, values: [contentParts[0].text.charCodeAt(0), 1] })).reverse() }
    }
  }
  const provider = defineEmbeddingProviderPlugin({
    id: 'embedding-fixture', displayName: 'offline', routes: ['embedding-fixture'],
    setup(registrar) { registrar.registerEmbeddingAdapter(new Adapter()) },
  })
  const runtime = await sdk.core.createAgentRuntime({ providers: [provider] })
  const model = runtime.embeddingModel({ provider: 'embedding-fixture', model: 'local',
    batchLimits: { maxItems: 2 }, concurrency: 1 })
  return {
    measure: () => model.embedMany({ values: ['a', 'b', 'c'], purpose: 'retrieval-document' }),
    check(result) { assert.deepEqual(result.embeddings, [[97, 1], [98, 1], [99, 1]]) },
    close: () => runtime.close(),
  }
}

async function reuse({ core, agent }) {
  const registry = new core.ModelRegistry()
  registry.registerAdapter(['local'], new class extends core.ModelAdapter {
    async *stream() {
      yield { type: 'text-delta', index: 0, text: 'ok' }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'ok' } }
      yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const session = agent.defineAgent({ id: 'reuse', provider: 'local', model: 'gpt-6-luna',
    mode: 'basic', instructions: 'Review.', compaction: false }).createSession({ registry })
  await session.run('open')
  return { measure: async () => (await session.run('again')).text, check: value => assert.equal(value, 'ok'), close: () => session.close() }
}

export async function fixture(name, sdk, root) {
  const job = name === 'embedMany' ? await embedding(sdk, root)
    : name === 'reuse' ? await reuse(sdk) : plans[name].create(sdk)
  const project = value => canonicalJson(name === 'embedMany' ? value.embeddings : stableOutput(name, value))
  const first = await job.measure()
  job.check(first)
  const expected = project(first)
  return {
    expected,
    measure: () => job.measure(),
    check(value) {
      job.check(value)
      assert.equal(project(value), expected)
    },
    close: () => job.close?.(),
  }
}
