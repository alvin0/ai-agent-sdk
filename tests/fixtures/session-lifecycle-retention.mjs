import './core-source-rust-runtime.mjs'
import assert from 'node:assert/strict'
import { setImmediate } from 'node:timers/promises'
import { runtimeSessionConfiguration } from '../../packages/core/src/agent/define/session/runtime-binding.ts'
import { createMemorySpillStore } from '../../packages/core/src/agent/tool/output-budget/memory-store.ts'
import { defineMemoryStore } from '../../packages/core/src/composition/memory/definition.ts'
import { createRuntimeCompositionOwner } from '../../packages/core/src/composition/runtime/owner.ts'
import { defineToolSource } from '../../packages/core/src/composition/tool-source/definition.ts'
import { ModelAdapter } from '../../packages/core/src/contract/adapter.ts'

assert.ok(global.gc, 'Run Node with --expose-gc')

class CompleteAdapter extends ModelAdapter {
  async * stream() {
    yield { type: 'block-end', index: 0, block: { type: 'text', text: 'ok' } }
    yield { type: 'finish', reason: { kind: 'stop' } }
  }
}

const runtime = await createRuntimeCompositionOwner({ providers: [{
  kind: 'model-provider-plugin', apiVersion: 1, id: 'fixture', displayName: 'Fixture', family: 'offline',
  routes: ['offline'], defaultModel: { provider: 'offline', id: 'fixture' },
  setup(registrar) { registrar.registerAdapter(['offline'], new CompleteAdapter()) },
}] })
const agent = runtime.agent({ id: 'lifecycle-retention', instructions: 'Reply ok', compaction: false })
const sessions = []
const lifecycles = []
const ended = []
// Capture the sessions actually registered for runtime shutdown. The owned
// stream no longer passes through the private createRunHandle adapter.
const tracker = runtime.sessionLifecycles
const original = tracker.add
tracker.add = function (session, ref) {
  sessions.push(new WeakRef(session))
  lifecycles.push(new WeakRef(session.lifecycle))
  return original.call(this, session, ref)
}

async function run(label, options) {
  const session = agent.createSession({ ...options, lifecycleHooks: {
    SessionEnd: [{ handler: ({ reason }) => { ended.push([label, reason]) } }],
  } })
  assert.equal((await session.run('answer ok')).text, 'ok')
  return session
}

async function runDropped(count) {
  const started = []
  for (let index = 0; index < count; index++) {
    started.push(await run(`dropped ${index}`))
  }
  assert.equal(runtime.sessionLifecycles.size, count + 1)
  assert.equal(sessions.length, count)
  assert.equal(lifecycles.length, count)
  for (const session of started) sessions.push(new WeakRef(session))
}

const remaining = refs => refs.filter(ref => ref.deref() !== undefined).length
try {
  const live = await run('live')
  sessions.pop()
  lifecycles.pop()
  await runDropped(12)
  for (let index = 0; index < 40; index++) {
    await setImmediate()
    global.gc()
    await setImmediate()
    if (runtime.sessionLifecycles.size === 1) break
  }
  const retained = {
    sessions: remaining(sessions), lifecycles: remaining(lifecycles), tracked: runtime.sessionLifecycles.size,
  }
  assert.deepEqual(ended, [], 'GC must not fire SessionEnd')
  const closed = await run('explicit', {
    memory: {
      store: defineMemoryStore({ id: 'retention-store', load: async () => undefined,
        commit: async () => ({ revision: 'r1' }) }),
      bindingId: 'retention-binding', scope: { kind: 'conversation', namespace: 'retention' },
      requirement: 'required',
    },
    spillStore: createMemorySpillStore(),
    toolSources: [defineToolSource({ id: 'retention-tools', snapshot: () => ({ revision: 'r1', tools: [] }) })],
  })
  const underlying = sessions.at(-1).deref()
  const binding = runtimeSessionConfiguration(underlying)
  assert.ok(binding.memory && binding.spillStore && binding.prepareTools)
  assert.equal(runtime.sessionLifecycles.size, 2)
  const snapshot = closed.snapshot()
  assert.equal(snapshot.memoryBindingId, 'retention-binding')
  await closed.close()
  assert.equal(runtime.sessionLifecycles.size, 1)
  assert.deepEqual(closed.snapshot(), snapshot)
  assert.deepEqual(runtimeSessionConfiguration(underlying), {
    provider: 'offline', model: 'fixture', memoryBindingId: 'retention-binding',
  })
  await runtime.close()
  assert.equal(live.isRunning, false)
  assert.deepEqual({ retained, ended }, { retained: { sessions: 0, lifecycles: 0, tracked: 1 },
    ended: [['explicit', 'close'], ['live', 'close']] })
} finally {
  delete tracker.add
  await runtime.close()
}
