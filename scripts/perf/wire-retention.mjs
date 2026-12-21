// node --expose-gc --experimental-transform-types scripts/perf/wire-retention.mjs native
import assert from 'node:assert/strict'
import { setImmediate } from 'node:timers/promises'
import { loadSdk } from './p1-agent-ab.mts'
import { installRustRuntime } from '../../packages/core/src/internal/rust-runtime/index.ts'
import { runEffects } from '../../packages/core/src/internal/rust-host/run-engine-effects.ts'

const backend = process.argv[2]
assert(backend === 'native' || backend === 'wasm')
let binding
await loadSdk(backend, value => { binding = value; return value }, process.env.PRIOR)
let state
installRustRuntime(backend, {
  ...binding,
  coreJsGlue(key, args) {
    if (key === 'runEffects' && args[0] === 'bindEffects') state = args[1]
    return binding.coreJsGlue(key, args)
  },
})

const never = () => new Promise(() => {})
function abandonPull() {
  const registry = { stream() { return { [Symbol.asyncIterator]() { return { next: never } } } } }
  const request = { provider: 'offline', model: 'gpt-6-luna', signal: new AbortController().signal }
  runEffects(registry, request, [])
  const ref = new WeakRef(state)
  void state.model.dispatch(1, { ...request, messages: [] })
  state = undefined
  return ref
}
function abandonCheckpoint() {
  const signal = new AbortController().signal
  const direct = { programHost: {}, hooks: { pending: never(), checkpoint() { return this.pending } } }
  const effects = runEffects({}, { signal }, [], undefined, undefined, direct)
  const ref = new WeakRef(state)
  let called = false
  state.host.attachProgram = (_host, _attachment, _call, input) => {
    called = true
    void input.checkpoint({}, signal)
    return () => {}
  }
  const tool = { call: { callId: 'fixture' }, tool: { name: 'fixture', execute: () => 1 } }
  const args = state.leases.store({ slot: 0, tool, checkpoint: {} })
  effects.perform({ kind: 'startTool', slot: 0, id: 1, args, action: { op: 'callUser', args: [{}] } })
  assert(called)
  state = undefined
  return ref
}
function abandonHook() {
  const handles = { direct: { hooks: { pending: never(), afterToolBatch() { return this.pending } } } }
  const ref = new WeakRef(handles)
  void binding.coreJsGlue('runEffects', ['afterBatch', handles, { invoke: true }, [], new AbortController().signal])
  return ref
}
assert(global.gc, 'pass --expose-gc')
const checks = { pull: abandonPull(), hook: abandonHook(), checkpoint: abandonCheckpoint() }
for (let i = 0; i < 12; i++) {
  await setImmediate()
  global.gc()
}
const retained = Object.keys(checks).filter(name => checks[name].deref())
assert.deepEqual(retained, [], 'abandoned operations retained')
console.log(backend, 'released abandoned pull, hook and checkpoint')
