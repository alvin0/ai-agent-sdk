// Deterministic correctness checks only. Run each backend in a fresh process.
// The control directory contains packages/core/dist, sdk.node and sdk-wasm.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { registerHooks } from 'node:module'
import { cases, loadSdk, stableOutput, canonicalJson } from './p1-agent-ab.mts'
import { rustRuntimeBackend } from '../../packages/core/dist/internal/rust-runtime/index.js'
import { assertSkillActivationPolicy } from '../../packages/core/fixtures/shared/skill-activation.js'
import { assertRunEngineEvidence } from '../../packages/core/fixtures/shared/run-engine-evidence.js'
import { contextOptimizationEvidence } from '../../packages/core/fixtures/shared/context-optimization.js'
import { logicReviewEvidence } from '../../packages/core/fixtures/shared/logic-review.js'
import { overflowEvidence } from '../../packages/core/fixtures/shared/overflow.js'
import { providerTopologyEvidence } from '../../packages/core/fixtures/shared/provider-topology.js'

const [backend, prior] = process.argv.slice(2)
assert(['wasm', 'native'].includes(backend) && prior)
const digest = value => createHash('sha256').update(canonicalJson(value)).digest('hex')
// The live session experiment counts its new entry independently in s3g-count.
// Keep the unchanged binding counts and callback interval checks here.
const s3g = process.argv[4] === '--s3g'
const additional = counts => s3g ? (counts.sessionFlow ?? 0) + (counts.managedFlow ?? 0) : 0
let active
function instrument(key, fn) {
  return function (...args) {
    if (active) {
      const name = s3g && key === 'coreJsGlue' && (args[0] === 'sessionFlow' || args[0] === 'managedFlow') ? args[0]
        : key === 'sessionHost' ? key + '.' + Object.keys(JSON.parse(args[0]))[0] : key
      active[name] = (active[name] ?? 0) + 1
    }
    const result = Reflect.apply(fn, this, args)
    // Include each invocation of the installed Rust function as a named entry.
    if (key === 'coreJsGlue' && (args[0] === 'sessionFlow' || args[0] === 'managedFlow') && args[1]?.length === 1 && typeof result === 'function')
      return instrument(args[0], result)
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

const sdks = [await loadSdk(backend, wrap, prior), await loadSdk(backend, wrap)]
assert.equal(rustRuntimeBackend(), backend)
const { core, agent } = sdks[1]
// The context optimizer loads its own tools and memory entry points. Resolve
// them to this exact SDK so they cannot auto-install the other carrier.
const pin = registerHooks({ resolve(specifier, context, next) {
  const match = /^@alvin0\/ai-agent-sdk-core(?:\/(tools|memory|embedding|provider))?$/.exec(specifier)
  if (!match) return next(specifier, context)
  return { shortCircuit: true, url: new URL('../../packages/core/dist/' + (match[1] ?? 'index') + '.js', import.meta.url).href }
} })
try {
  const { assertRuntimeContracts } = await import('../../packages/core/fixtures/shared/runtime-contracts.js')
  const evidence = [
    await assertRuntimeContracts(core, agent),
    await assertSkillActivationPolicy(await import('../../packages/core/dist/skills.js')),
    await assertRunEngineEvidence(core, agent),
    await overflowEvidence(core), await logicReviewEvidence(core),
    await providerTopologyEvidence(core), await contextOptimizationEvidence(core),
  ]
  assert.equal(rustRuntimeBackend(), backend)
  console.log('shared', digest(evidence), JSON.stringify(evidence))
} finally { pin.deregister() }

globalThis.fetch = () => { throw new Error('offline') }
async function boundaries({ agent, core }) {
  const log = []
  const sample = label => { log.push([label, active]); active = {} }
  let gate
  const registry = new core.ModelRegistry()
  registry.registerAdapter(['local'], new class extends core.ModelAdapter {
    async *stream() {
      sample('model')
      if (gate) await gate.promise
      yield { type: 'text-delta', index: 0, text: 'ok' }
      yield { type: 'block-end', index: 0, block: { type: 'text', text: 'ok' } }
      yield { type: 'usage', usage: { inputTokens: 1, outputTokens: 1, totalTokens: 2 } }
      yield { type: 'finish', reason: { kind: 'stop' } }
    }
  }())
  const define = id => agent.defineAgent({ id, provider: 'local', model: 'gpt-6-luna',
    mode: 'basic', instructions: 'Review.', compaction: false })
  const lead = define('lead'), worker = define('audit')
  const session = lead.createSession({ registry })
  await session.run('open')
  active = {}
  log.length = 0
  const run = session.run('again')
  sample('synchronous reentry')
  await run
  sample('terminal')
  await session.close()
  sample('closed')
  const team = agent.createManagedAgentTeam({ registry, lead, delegationMode: 'explicit', maxWorkers: 1, collaboration: false,
    workerFactory() { sample('source'); return worker },
    workerSessionOptionsFactory() { sample('overlay'); return { compaction: false } },
  })
  sample('team')
  try {
    const row = await team.spawn({ name: 'audit', task: 'Test', context: 'fresh' })
    sample('spawn')
    await team.awaitWorker(row.name)
    sample('awaitWorker')
  } finally { await team.dispose(); await team.team.dispose() }
  sample('dispose')
  gate = Promise.withResolvers()
  const held = agent.createManagedAgentTeam({ registry, lead, collaboration: true, maxWorkers: 2 })
  try {
    await held.spawn({ name: 'first', task: 'Review' })
    const mark = held.team.markPending.bind(held.team)
    held.team.markPending = (name, until) => {
      mark(name, until)
      sample('marked')
    }
    const pending = held.spawn({ name: 'queued', task: 'Verify', dependsOn: ['first'] })
    sample('returned')
    await pending
    assert(log.some(([label]) => label === 'marked'))
  } finally {
    gate.resolve()
    await held.dispose()
    await held.team.dispose()
  }
  sample('disposed held team')
  const late = []
  const snapshot = session.snapshot()
  assert(Object.isFrozen(snapshot))
  late.push(['retained snapshot', active])
  active = undefined
  const failure = new Error('factory failed')
  const broken = agent.createManagedAgentTeam({ registry, lead, delegationMode: 'explicit',
    collaboration: false, workerFactory() { throw failure } })
  try {
    active = {}
    await assert.rejects(broken.spawn({ name: 'broken', task: 'Test', context: 'fresh' }), e => e === failure)
    late.push(['rejected factory', active])
  } finally {
    active = undefined
    await broken.dispose()
    await broken.team.dispose()
  }
  return { log, late }
}

for (const [name, plan] of Object.entries(cases)) {
  const pair = sdks.map(sdk => plan.create(sdk))
  for (const work of pair) for (let i = 0; i < 3; i++) work.check(await work.measure())
  const counts = [{}, {}]
  let expected
  for (let i = 0; i < 8; i++) {
    for (const j of [i % 2, 1 - i % 2]) {
      active = counts[j]
      const value = await pair[j].measure()
      active = undefined
      pair[j].check(value)
      const hash = digest(stableOutput(name, value))
      expected ??= hash
      assert.equal(hash, expected, name)
    }
  }
  const totals = counts.map(t => Object.values(t).reduce((a, b) => a + b, 0) / 8)
  console.log(name, ...totals, expected)
  assert(totals[1] - additional(counts[1]) / 8 <= totals[0], JSON.stringify(counts))
}
const before = await boundaries(sdks[0])
const after = await boundaries(sdks[1])
console.log('intervals', JSON.stringify(before.log), JSON.stringify(after.log))
const intervals = log => !s3g ? log : log.map(([label, { sessionFlow, managedFlow, ...rest }]) => [label, rest])
assert.deepEqual(intervals(after.log), intervals(before.log))
const total = counts => Object.values(counts).reduce((sum, n) => sum + n, 0)
assert.deepEqual(after.late.map(([label]) => label), before.late.map(([label]) => label))
for (const [i, [label, counts]] of after.late.entries()) {
  const prior = before.late[i][1]
  console.log(label, total(prior), total(counts), JSON.stringify([prior, counts]))
  assert(total(counts) - additional(counts) <= total(prior), label)
}
