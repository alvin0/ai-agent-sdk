// M0 supplement. Run one child per lane and specimen in a granted window.
// Counts run separately. PERF_CTL and PERF_ACK are perf stat control FIFOs.
import assert from 'node:assert/strict'
import { existsSync, openSync, readFileSync, readSync, writeSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { join } from 'node:path'
import { install, define, factory, registry, text, turn } from './arch16/common.mjs'

const [lane, group, region] = process.argv.slice(2)
const quiet = process.env.ARCH16_QUIET_DIR
const check = region === '--check'
const count = check ? undefined : region
if (check) {
  assert(['batch', 'first', 'provider'].includes(group))
} else {
  assert(quiet && existsSync(join(quiet, 'quiet-granted')))
  assert.equal(readFileSync(join(quiet, 'quiet-request'), 'utf8').trim(), 'perf-arch')
}
assert(['native', 'wasm', 'typescript'].includes(lane))
globalThis.fetch = () => { throw new Error('Offline workloads only') }

const clock = () => check ? 0 : performance.now()
let imports = 0
let active = false
const rows = {}
const starts = new Map()
if (count && lane === 'wasm') {
  WebAssembly.Instance = new Proxy(WebAssembly.Instance, {
    construct(target, [module, bindings]) {
      for (const ns of Object.values(bindings)) {
        for (const [key, fn] of Object.entries(ns)) {
          if (typeof fn === 'function') ns[key] = function (...args) {
            if (active) imports++
            return Reflect.apply(fn, this, args)
          }
        }
      }
      return new target(module, bindings)
    },
  })
}
const native = count && lane === 'native'
const ctl = native && openSync(process.env.PERF_CTL, 'w')
const ack = native && openSync(process.env.PERF_ACK, 'r')
function toggle(enabled) {
  active = enabled
  if (native) {
    writeSync(ctl, enabled ? 'enable\n' : 'disable\n')
    const buf = Buffer.alloc(32)
    assert.match(buf.toString('ascii', 0, readSync(ack, buf)), /^ack/)
  }
}
function begin(key) {
  if (count && count !== key) return
  assert(!starts.has(key))
  starts.set(key, count ? imports : clock())
  if (count) toggle(true)
}
function end(key) {
  if (count && count !== key) return
  if (count) toggle(false)
  const spent = (count ? imports : clock()) - starts.get(key)
  assert(Number.isFinite(spent))
  starts.delete(key)
  const row = rows[key] ??= { n: 0, sum: 0 }
  row.n++
  row.sum += spent
}
globalThis.beginProbe = begin
globalThis.endProbe = end

// Mark only the original timed regions. Run the original assertions and fixtures.
function marked(file, ranges) {
  return registerHooks({
    load(url, context, next) {
      const result = next(url, context)
      if (!url.endsWith(file)) return result
      let source = Buffer.from(result.source).toString()
      for (const [key, anchor, first, after] of ranges) {
        const start = source.indexOf(anchor)
        const from = source.indexOf(first, start)
        const to = source.indexOf(after, from + first.length)
        assert(start >= 0 && from >= start && to > from, key)
        source = source.slice(0, from) + 'globalThis.beginProbe("' + key + '");' +
          source.slice(from, to) + 'globalThis.endProbe("' + key + '");' + source.slice(to)
      }
      return { ...result, source }
    },
  })
}

function appendBatch(sdk) {
  const history = new sdk.agent.History()
  const writes = Array.from({length: 10000}, (_, i) => ({event: {
    kind: 'user', message: { id: 'note-' + i, role: 'user', source: { kind: 'user' },
      content: [{type:'text', text:'Finding ' + i + ' about the local cache rollout.'}] },
  }}))
  begin('batch')
  const result = history.appendBatch(writes)
  end('batch')
  assert.equal(result.length, writes.length)
  for (const [i, item] of result.entries()) {
    assert.equal(item.seq, i + 1)
    assert.deepEqual(item.event, writes[i].event)
  }
}

async function runtime() {
  if (group === 'first') {
    begin('cold')
    const sdk = await install(lane)
    begin('first')
    begin('agent')
    const agent = define(sdk)
    end('agent')
    const routes = registry(sdk, () => text())
    begin('session')
    await turn(() => agent.createSession({ registry: routes }))
    end('session')
    end('first')
    end('cold')
    return
  }
  const sdk = await install(lane)
  if (group === 'smoke') {
    const create = factory(sdk)
    for (let i = 0; i < 100; i++) await turn(create)
    begin('smoke')
    for (let i = 0; i < 100; i++) await turn(create)
    end('smoke')
    return
  }
  if (group === 'batch') return appendBatch(sdk)
  const hooks = marked('/arch16/stress.mjs', [
    ['tools', 'function tools(', 'const result = await session.run', 'const ms = now()'],
    ['large', 'function large(', 'let received = 0', 'const ms = now()'],
    ['concurrent', 'function concurrent(', 'const times =', 'const elapsed ='],
    ['active', 'function active(', 'const pending =', 'held = await collect()'],
    ['append', 'function history(', 'for (const row of rows)', 'const append ='],
    ['project', 'function history(', 'const surface =', 'const project ='],
    ['compact', 'function history(', 'await session.compact()', 'const compact ='],
  ])
  const stress = await import('./arch16/stress.mjs')
  hooks.deregister()
  await stress[group](sdk, lane)
}

async function provider() {
  const fixtureUrl = new URL(process.env.PR0_FIXTURE ?? './arch18-provider/fixtures.mjs', import.meta.url)
  // Register one additional original test in PR0 without editing either fixture.
  const addCase = registerHooks({
    load(url, context, next) {
      const result = next(url, context)
      if (url !== fixtureUrl.href) return result
      const source = Buffer.from(result.source).toString().replace('const names = {',
        "const names = { 'names both headers and the option': 'P4',")
      return { ...result, source }
    },
  })
  const fixture = await import(fixtureUrl)
  addCase.deregister()
  const load = await fixture.setup(lane === 'typescript' ? 'ts' : lane, group, false)
  if (group === 'mcp') return measureMcp(load)
  return properties(fixture)
}

async function measureMcp(load) {
  const { mcp, peerCase } = await import('./p3-boundary-ab.mts')
  for await (const job of mcp(load, /^mcp/)) {
    const peer = await peerCase(job.name)
    await job.prepare()
    await peer.prepare()
    begin(job.name)
    const { output } = await job.run()
    end(job.name)
    const control = await peer.run()
    await job.finish()
    await peer.finish()
    assert.deepEqual(control.output, { names: output.names, replies: output.replies })
  }
}

async function properties(fixture) {
  const headers = marked('/copilot-adapter-headers.spec.ts', [
    ['setup23', 'resolves the credential once', 'const counted = countingStore()', 'for (const [index, count]'],
    ['setup4', 'names both headers and the option', 'const adapter = copilotAdapter(',
      'const outcome = await generate'],
  ])
  globalThis.construct41 = build => {
    begin('setup41')
    const adapter = build()
    end('setup41')
    return adapter
  }
  const split = registerHooks({
    load(url, context, next) {
      const result = next(url, context)
      if (!url.endsWith('/copilot-cross-provider-errors.spec.ts')) return result
      const source = result.source.replaceAll(
        /referenceFor\(referenceDeployment\.impl\)|copilotFor\(endpoint, deployment\.impl\)/g,
        'globalThis.construct41(() => $&)')
      return { ...result, source }
    },
  })
  const { cases } = fixture
  for (const name of ['attempts','adapter-headers','cross-provider-errors']) {
    await import('../../tests/unit/copilot-' + name + '.spec.ts')
  }
  split.deregister()
  headers.deregister()
  assert.equal(cases.size, 7)
  await runCases(cases)
}

async function runCases(cases) {
  for (const [key, fn] of cases) {
    const setup = { 'P23': 'setup23', 'P4':'setup4', 'P41 message':'setup41' }[key]
    if (count ? count !== key && setup !== count : !setup) continue
    begin(key)
    await fn()
    end(key)
    if (setup && (!count || count === setup)) assert.equal(rows[setup].n, key === 'P41 message' ? 196 : 100)
  }
}
if (group === 'provider' || group === 'mcp') await provider()
else await runtime()
assert.equal(starts.size, 0)
if (count) assert(rows[count]?.n)
const peakKiB = check || count ? undefined : process.resourceUsage().maxRSS
console.log(JSON.stringify({ lane, group, count, rows, peakKiB }))
