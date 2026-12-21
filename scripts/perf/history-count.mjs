// Run once per carrier and snapshot. PRIOR points to an archived dist and carrier pair.
import assert from 'node:assert/strict'
import { cases, loadSdk, stableOutput } from './p1-agent-ab.mts'
import { define, registry, text } from './arch16/common.mjs'

const [, , lane, selected, count = '6'] = process.argv
const plans = { ...cases }
for (const compact of [true,false]) plans[compact ? 'compact' : 'append'] = {
  create(sdk) {
    const rows = Array.from({length:128}, (_,i) => ({
      kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
        content: [{ type: 'text', text: 'Finding ' + i + ' about the local cache rollout.' }] },
    }))
    return {
      async measure() {
        const h = new sdk.agent.History()
        for (const row of rows) h.append(row)
        if (!compact) return h.entries().length
        const routes = registry(sdk, async function* () {yield* text('## Primary Request and Intent\n- Check the cache rollout.\n## Next Step\n- Review.')})
        const session = define(sdk, {compaction: {auto:false,maxInputTokens:100,retainTokens:10,compactionRetries:0,maxOverflowRetries:1,maxSummaryTokens:512}}).createSession({registry:routes, history:h})
        try {
          await session.compact()
          assert.equal(h.entries().at(-1).event.status, 'completed')
          return h.surface().length
        } finally { await session.close() }
      },
      check(n){assert.equal(n,compact ? 2 : 128)},
    }
  },
}
let entries = 0
const seen = new Set()
function instrument(binding) {
  const wrapped = { ...binding }
  for (const [name, fn] of Object.entries(binding)) {
    if (typeof fn !== 'function') continue
    const proto = fn.prototype
    if (proto && !seen.has(proto)) {
      seen.add(proto)
      for (const [key, desc] of Object.entries(Object.getOwnPropertyDescriptors(proto))) {
        if (!desc.configurable || key === 'constructor' || typeof desc.value !== 'function') continue
        Object.defineProperty(proto, key, { ...desc, value: new Proxy(desc.value, {
          apply(target, self, args) { entries++; return Reflect.apply(target, self, args) },
        }) })
      }
    }
    wrapped[name] = new Proxy(fn, {
      apply(target, self, args) {
        entries++
        return Reflect.apply(target, self, args)
      },
      construct(target, args, derived) { entries++; return Reflect.construct(target, args, derived) },
    })
  }
  return wrapped
}

// With a workload and repetition count, use unwrapped bindings. For native,
// take the difference between napi-count totals at six and two repeats.
let imports = 0
if (selected && lane === 'wasm') {
  WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
    construct(target, args) {
      for (const mod of Object.values(args[1])) {
        for (const [key, fn] of Object.entries(mod)) {
          if (typeof fn === 'function') mod[key] = (...args) => { imports++; return fn(...args) }
        }
      }
      return Reflect.construct(target, args)
    },
  })
}
const sdk = await loadSdk(lane, selected ? undefined : instrument, process.env.PRIOR)
const names = selected ? [selected] : ['append','compact','history-128','history-4096','team-3','program-4','agent-3x4']
for (const name of names) {
  const job = plans[name].create(sdk)
  const project = value => stableOutput(name, value)
  const expected = project(await job.measure())
  const rows = []
  for (let n = 0; n < Number(count); n++) {
    entries = imports = 0
    const result = await job.measure()
    rows.push(selected ? imports : entries)
    job.check(result)
    assert.deepEqual(project(result), expected)
  }
  console.log(lane, name, JSON.stringify(rows))
}
