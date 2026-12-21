// PRIOR contains an archived packages/core/dist, sdk.node and sdk-wasm.
import assert from 'node:assert/strict'
import { cases, loadSdk, canonicalJson, stableOutput } from './p1-agent-ab.mts'
const [, , lane, selected, count = '6'] = process.argv
let entries = 0
const names = new Map()
function entry(name, args) {
  entries++
  if (!process.env.W4G_DETAIL) return
  const key = name === 'coreJsGlue' && args[0] === 'runEffects' ? name + '/runEffects/' + args[1][0] : name
  names.set(key, (names.get(key) ?? 0) + 1)
}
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
          apply(target, self, args) { entry(name + '.' + key, args); return Reflect.apply(target, self, args) },
        }) })
      }
    }
    wrapped[name] = new Proxy(fn, {
      apply(target, self, args) {
        entry(name, args)
        return Reflect.apply(target, self, args)
      },
      construct(target, args, derived) { entry(name, args); return Reflect.construct(target, args, derived) },
    })
  }
  return wrapped
}
let imports = 0
if (lane === 'wasm') {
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
const sdk = await loadSdk(lane, instrument, process.env.PRIOR)
async function embedding() {
  const load = key => import(`${process.env.PRIOR}/packages/core/dist/${key}.js`)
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
const job = selected === 'embedMany' ? await embedding() : cases[selected].create(sdk)
const project = output => canonicalJson(selected === 'embedMany' ? output.embeddings : stableOutput(selected, output))
const expected = project(await job.measure())
for (let i = 0; i < Number(count); i++) {
  names.clear()
  entries = imports = 0
  const result = await job.measure()
  console.log(selected, lane, entries, imports)
  if (names.size) console.error(JSON.stringify(Object.fromEntries(names)))
  job.check(result)
  assert.equal(project(result), expected)
}
await job.close?.()
