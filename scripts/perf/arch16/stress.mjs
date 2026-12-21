import assert from 'node:assert/strict'
import { createHook } from 'node:async_hooks'
import { registerHooks } from 'node:module'
import { engineStarts } from '../p1-agent-ab.mts'
import { setImmediate as tick } from 'node:timers/promises'
import { collect, define, factory, memory, MiB, now, registry, text, turn, root, file } from './common.mjs'

export async function concurrent(sdk) {
  const create = factory(sdk, async function* () { await tick(); yield* text() })
  for (let i = 0; i < 10; i++) await turn(create)
  await collect()
  const start = now()
  const times = await Promise.all(Array.from({ length: 100 }, async () => {
    const t = now()
    await turn(create)
    return now() - t
  }))
  const elapsed = now() - start
  times.sort((a, b) => a - b)
  return { perSecond: 100000 / elapsed, p50: times[49], p99: times[98], elapsed }
}

export async function active(sdk) {
  let entered = 0
  const ready = Promise.withResolvers()
  const release = Promise.withResolvers()
  const create = factory(sdk, async function* () {
    if (++entered === 1000) ready.resolve()
    await release.promise
    yield* text()
  })
  const base = await collect()
  const pending = Promise.all(Array.from({ length: 1000 }, () => turn(create)))
  let held
  try {
    await Promise.race([ready.promise, pending])
    assert.equal(entered, 1000)
    held = await collect()
  } finally {
    release.resolve()
    await pending
  }
  return { base, held, end: await collect(), entered }
}

export async function cancel(sdk) {
  let state = 0x1642
  const points = Array(16).fill(0)
  const timers = new Set()
  const hook = createHook({
    init(id, type) { if (type === 'Timeout') timers.add(id) },
    destroy(id) { timers.delete(id) },
  })
  const resources = () => process.getActiveResourcesInfo().filter(x => x !== 'PipeWrap' && x !== 'TTYWrap').sort()
  const before = resources()
  const handles = new Set(process._getActiveHandles())
  let settled = 0
  let exited = 0
  hook.enable()
  try {
    for (let i = 0; i < 256; i++) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0
      const point = state >>> 28
      points[point]++
      const controller = new AbortController()
      const create = factory(sdk, async function* () {
        try {
          for (let j = 0; j < 32; j++) {
            await tick()
            yield { type: 'text-delta', index: 0, text: 'x' }
          }
          throw new Error('missed abort')
        } finally { exited++ }
      })
      const session = create()
      try {
        const run = session.stream('Check.', { signal: controller.signal })
        const drain = async () => {
          let seen = 0
          for await (const event of run) {
            if (event.type === 'text-delta' && seen++ === point) controller.abort()
          }
        }
        const [stream, result, report] = await Promise.allSettled([drain(), run.result, run.report])
        assert(controller.signal.aborted)
        assert.equal(stream.status, 'rejected')
        assert.equal(result.status, 'rejected')
        assert.equal(report.status, 'fulfilled')
        assert.equal(report.value.status, 'aborted')
        settled += 3
      } finally { await session.close() }
    }
  } finally {
    await collect()
    await tick()
    hook.disable()
  }
  await tick()
  await tick()
  const after = resources()
  assert.equal(exited, 256)
  const extraHandles = process._getActiveHandles().filter(h => !handles.has(h)).map(h => h.constructor.name)
  assert(points.every(n => n > 0))
  return { before, after, extraHandles, settled, exited, points, outstanding: timers.size }
}

async function http(lane) {
  // Provider-http uses bare imports. Its Node entry would auto-select native,
  // replacing the explicitly installed WASM instance. Resolve to the same
  // distribution as loadSdk for this import only.
  const dist = file(root(lane), 'packages/core/dist') + '/'
  const hooks = registerHooks({
    resolve(specifier, context, next) {
      const core = /^@alvin0\/ai-agent-sdk-core(?:\/(provider|embedding))?$/.exec(specifier)
      return core ? { url: dist + (core[1] ?? 'index') + '.js', shortCircuit: true } : next(specifier, context)
    },
  })
  try {
    return await import(file(root(lane), 'packages/provider-http/dist/index.js'))
  } finally {
    hooks.deregister()
  }
}

export async function large(sdk, lane) {
  const { parseSse } = await http(lane)
  const starts = engineStarts.AgentSessionEngine
  const count = 1280
  const delta = 'z'.repeat(16384)
  const bytes = new TextEncoder().encode('data: ' + JSON.stringify({ text: delta }) + '\n\n')
  let sent = 0
  const source = new ReadableStream({
    pull(controller) {
      if (sent === count) return controller.close()
      controller.enqueue(bytes.slice())
      sent++
    },
  })
  const base = await collect()
  const peak = { ...base }
  const sample = () => {
    for (const [k, v] of Object.entries(memory())) if (v !== null) peak[k] = Math.max(peak[k], v)
  }
  const routes = registry(sdk, async function* () {
    for await (const event of parseSse(source)) {
      const { text } = JSON.parse(event.data)
      yield { type: 'text-delta', index: 0, text }
    }
    yield { type: 'block-end', index: 0, block: { type: 'text', text: delta.repeat(count) } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  })
  const session = define(sdk).createSession({
    registry: routes, historyLimits: { maxEntryBytes: 64 * MiB, maxBytes: 128 * MiB },
    eventBufferLimits: { maxBytes: 512 * MiB }, runtimeLimits: { maxModelResponseBytes: 96 * MiB },
  })
  const start = now()
  let received = 0
  try {
    const run = session.stream('Check.')
    for await (const event of run) {
      if (event.type === 'text-delta') {
        assert.equal(event.text, delta)
        received++
      }
      sample()
    }
    const response = await run.result
    assert.equal(response.text.length, count * delta.length)
    assert.equal(received, count)
    sample()
  } finally { await session.close() }
  const ms = now() - start
  if (lane !== 'typescript') {
    const runtime = await import(file(root(lane), 'packages/core/dist/internal/rust-runtime/index.js'))
    assert.equal(runtime.rustRuntimeBackend(), lane)
    assert.equal(engineStarts.AgentSessionEngine - starts, 1)
  }
  return { ms, received, textBytes: delta.length * count, base, peak, maxRssKiB: process.resourceUsage().maxRSS }
}

export async function tools(sdk) {
  let round = 0
  const executed = new Set()
  const read = sdk.agent.defineTool({
    name: 'read', description: 'Read a record.', parameters: { type: 'object' },
    execute({ row }) {
      assert.equal(executed.has(row), false)
      executed.add(row)
      return { row }
    },
  })
  const routes = registry(sdk, async function* () {
    const offset = round++ * 100
    if (offset === 1000) return yield* text()
    assert(offset < 1000)
    for (let index = 0; index < 100; index++) {
      const row = offset + index
      yield { type: 'block-end', index, block: {
        type: 'tool-call', id: sdk.core.ToolCallId('read-' + row), name: 'read', arguments: JSON.stringify({ row }),
      } }
    }
    yield { type: 'finish', reason: { kind: 'tool-calls' } }
  })
  const session = define(sdk, { tools: [read], maxToolCalls: 1001, maxTurns: 20 }).createSession({ registry: routes })
  try {
    const t = now()
    const result = await session.run('Read the records.')
    const ms = now() - t
    assert.equal(executed.size, 1000)
    assert.equal(result.outcome.toolCalls, 1000)
    assert.equal(result.text, 'OK')
    assert.equal(round, 11)
    return { ms, calls: executed.size }
  } finally { await session.close() }
}

export async function history(sdk) {
  const history = new sdk.agent.History()
  const rows = Array.from({ length: 10000 }, (_, i) => ({
    kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
      content: [{ type: 'text', text: 'Finding ' + i + ' about the local cache rollout.' }] },
  }))
  const start = now()
  for (const row of rows) history.append(row)
  const append = now() - start
  const entries = history.entries()
  const t = now()
  const surface = sdk.agent.projectHistorySurface(entries)
  const project = now() - t
  assert.equal(surface.length, 10000)
  assert.equal(surface.at(-1).message.id, 'note-9999')
  const routes = registry(sdk, () => text('## Primary Request and Intent\n- Check the cache rollout.\n## Next Step\n- Review.'))
  const session = define(sdk, {
    compaction: { auto: false, maxInputTokens: 100, retainTokens: 10, compactionRetries: 0,
      maxOverflowRetries: 1, maxSummaryTokens: 512 },
  }).createSession({ registry: routes, history })
  try {
    const before = now()
    await session.compact()
    const compact = now() - before
    assert.equal(history.entries().at(-1).event.status, 'completed')
    const remaining = history.surface().length
    assert(remaining < 10000)
    return { append, project, compact, remaining }
  } finally { await session.close() }
}
