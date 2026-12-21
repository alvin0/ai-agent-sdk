// One fresh Node process per archived carrier. For native open a zeroed 8-byte file on fd 3.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readSync } from 'node:fs'
import { cases, loadSdk, stableOutput, canonicalJson } from './p1-agent-ab.mts'
const [backend, prior] = process.argv.slice(2)
let imports = 0
if (backend === 'wasm') WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
  construct(target, args) {
    for (const mod of Object.values(args[1])) for (const [key, fn] of Object.entries(mod))
      if (typeof fn === 'function') mod[key] = (...args) => { imports++; return fn(...args) }
    return Reflect.construct(target, args)
  },
})
const bytes = Buffer.alloc(8)
function low() {
  if (backend === 'wasm') return imports
  assert.equal(readSync(3, bytes, 0, 8, 0), 8)
  return Number(bytes.readBigUInt64LE())
}
const digest = value => createHash('sha256').update(canonicalJson(value)).digest('hex')
let active
function instrument(key, fn) {
  return function (...args) {
    if (active) {
      const name = key === 'coreJsGlue' ? key + '.' + args[0] : key === 'sessionHost' ? key + '.' + Object.keys(JSON.parse(args[0]))[0] : key
      active[name] = (active[name] ?? 0) + 1
    }
    const result = Reflect.apply(fn, this, args)
    // Include each invocation of the installed Rust function as a named entry.
    if (key === 'coreJsGlue' && (args[0] === 'sessionFlow' || args[0] === 'managedFlow') && args[1]?.length === 1 && typeof result === 'function')
      return instrument('coreJsGlue.' + args[0], result)
    return result
  }
}
function wrap(binding) {
  const out = { ...binding }
  for (const [name, fn] of Object.entries(binding)) {
    if (typeof fn !== 'function') continue
    if (!/^[A-Z_]/.test(name)) out[name] = instrument(name, fn)
    else if (fn.prototype) {
      for (const [key, desc] of Object.entries(Object.getOwnPropertyDescriptors(fn.prototype))) {
        if (typeof desc.value === 'function' && key !== 'constructor' && desc.writable)
          Object.defineProperty(fn.prototype, key, { ...desc, value: instrument(name + '.' + key, desc.value) })
      }
      out[name] = new Proxy(fn, {
        construct(target, args, derived) {
          if (active) active[name] = (active[name] ?? 0) + 1
          return Reflect.construct(target, args, derived)
        },
      })
    }
  }
  return out
}


const sdk = await loadSdk(backend, wrap, prior)
globalThis.fetch = () => { throw new Error('offline') }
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
  const session = agent.defineAgent({ id:'reuse', provider:'local', model:'gpt-6-luna',
    mode:'basic', instructions:'Review.', compaction:false }).createSession({ registry })
  await session.run('open')
  return { measure:async () => (await session.run('again')).text, check:value=>assert.equal(value,'ok'), close:()=>session.close() }
}
for (const name of ['agent-3x4','agent-stream-3x4','team-3','team-12','reuse']) {
  const work = name === 'reuse' ? await reuse(sdk) : cases[name].create(sdk)
  for (let i=0;i<2;i++) work.check(await work.measure())
  const rows=[]
  for (let i=0;i<5;i++) {
    global.gc()
    await new Promise(resolve=>setImmediate(resolve))
    active={}
    const start=low()
    const value=await work.measure()
    const calls=low()-start
    const entries=active
    active=undefined
    work.check(value)
    assert(calls > 0)
    rows.push({named:Object.values(entries).reduce((a,b)=>a+b,0),calls,digest:digest(stableOutput(name,value)),entries})
  }
  console.log(JSON.stringify({name,rows}))
  await work.close?.()
}
