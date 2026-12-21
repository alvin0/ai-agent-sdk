// Arch16 rows. Keep batch admission, profilers and counters out of the timing series.
import assert from 'node:assert/strict'
import { loadSdk } from '../p1-agent-ab.mts'
import { define, registry, text } from '../arch16/common.mjs'
assert.equal(process.env.ARCH17_GRANTED, '1')
globalThis.fetch = () => { throw Error('offline') }
const [lane, mode, count] = process.argv.slice(2)
const rows = Array.from({ length: 10000 }, (_, i) => ({
  kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
    content: [{ type: 'text', text: 'Finding ' + i + ' about the local cache rollout.' }] },
}))
const buckets = {}
let bin = 'setup'
function bucket() { return buckets[bin] ??= {} }
function add(k, amount = 1) { const b = bucket(); b[k] = (b[k] ?? 0) + amount }
if (mode === 'hooks' && lane === 'wasm') {
  WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
    construct(t, args) {
      for (const m of Object.values(args[1])) for (const [k, fn] of Object.entries(m)) {
        if (typeof fn === 'function') m[k] = (...a) => { add('imports'); return fn(...a) }
      }
      return Reflect.construct(t, args)
    },
  })
}
const sdk = await loadSdk(lane, binding => {
  if (mode !== 'hooks') return binding
  return { ...binding, coreJsGlue(key, args) {
    add(key)
    if (key === 'historyHost' && args[0] === 'create') {
      for (const [name, fn] of Object.entries(args[1])) {
        if (typeof fn !== 'function') continue
        args[1][name] = function (...a) {
          add('hook.' + name)
          return Reflect.apply(fn, this, a)
        }
      }
    }
    return binding.coreJsGlue(key, args)
  } }
})
const clock = () => Number(process.hrtime.bigint()) / 1000
function append(n, detail) {
  const t = clock()
  const h = new sdk.agent.History()
  const start = clock()
  const points = []
  let previous = start
  for (let i = 0; i < n; i++) {
    if (mode === 'hooks') bin = i < 2 ? 'seed' : i < 1000 ? 'early' : i >= 9000 ? 'late' : 'middle'
    h.append(rows[i])
    if (detail && (i + 1) % 500 === 0) {
      const end = clock()
      points.push([i + 1, (end - start) / (i + 1), (end - previous) / 500])
      previous = end
    }
  }
  const end = clock()
  bin = 'verify'
  return { h, constructor: start - t, start, end, points }
}
function check(h, n) {
  const all = h.entries()
  assert.equal(all.length, n)
  assert.equal(all.at(-1).event.message.id, 'note-' + (n - 1))
  assert(Object.isFrozen(all.at(-1).event.message.content[0]))
}
async function compact(h) {
  let called, done, width
  const routes = registry(sdk, async function* (input) {
    called = clock()
    width = input.messages.length
    yield* text('## Primary Request and Intent\n- Check the cache rollout.\n## Next Step\n- Review.')
    done = clock()
  })
  const session = define(sdk, { compaction: { auto: false, maxInputTokens: 100, retainTokens: 10,
    compactionRetries: 0, maxOverflowRetries: 1, maxSummaryTokens: 512 } }).createSession({ registry: routes, history: h })
  try {
    const start = clock()
    await session.compact()
    const end = clock()
    assert.equal(h.entries().at(-1).event.status, 'completed')
    assert.equal(h.surface().length, 2)
    return { start, end, width, before: called - start, after: end - done, adapter: done - called }
  } finally { await session.close() }
}
if (mode === 'timing') {
  check(append(2000, false).h, 2000)
  global.gc()
  const { h, ...times } = append(10000, true)
  check(h, 10000)
  const result = await compact(h)
  const writes = rows.map(event => ({ event }))
  const batch = new sdk.agent.History()
  global.gc()
  const t = clock()
  batch.appendBatch(writes)
  const batchUs = clock() - t
  check(batch, 10000)
  assert.deepEqual(batch.entries().map(e => e.event.message.id), rows.map(e => e.message.id))
  console.log(JSON.stringify({ ...times, compact: result, batchUs }))
} else if (mode === 'profile') {
  check(append(2000, false).h, 2000)
  for (let i = 0; i < Number(count); i++) {
    global.gc()
    const { h, start, end } = append(10000, false)
    const result = await compact(h)
    console.log(JSON.stringify({ start, end, compact: result }))
  }
} else {
  const n = Number(count)
  check(append(n, false).h, n)
  console.log(JSON.stringify(buckets))
}
