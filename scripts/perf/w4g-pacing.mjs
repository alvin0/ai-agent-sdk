// Compare microtask positions of host calls on archived wire 3 and W4g builds.
import assert from 'node:assert/strict'
import { cases, loadSdk } from './p1-agent-ab.mts'

const sdk = await loadSdk(process.argv[2], undefined, process.env.PRIOR)
let turn = 0
const log = []
function observe(owner, key) {
  const fn = owner[key]
  owner[key] = function (...args) {
    log.push([key, turn])
    return Reflect.apply(fn, this, args)
  }
}
class Registry extends sdk.core.ModelRegistry {
  registerAdapter(routes, adapter) {
    const stream = adapter.stream
    adapter.stream = function (...args) {
      log.push(['stream', turn])
      const iterator = Reflect.apply(stream, this, args)
      observe(iterator, 'next')
      observe(iterator, 'return')
      return iterator
    }
    return super.registerAdapter(routes, adapter)
  }
}
const wrapped = {
  core: { ...sdk.core, ModelRegistry: Registry },
  agent: {
    ...sdk.agent,
    defineTool(tool) {
      observe(tool, 'parse')
      observe(tool, 'execute')
      return sdk.agent.defineTool(tool)
    },
  },
}
for (const name of ['agent-3x4', 'agent-stream-3x4']) {
  const job = cases[name].create(wrapped)
  log.length = turn = 0
  let active = true
  function advance() {
    if (active && ++turn < 10000) queueMicrotask(advance)
  }
  queueMicrotask(advance)
  const value = await job.measure()
  active = false
  job.check(value)
  assert(turn < 10000)
  assert.equal(log.filter(([k]) => k === 'execute').length, 12)
  assert.equal(log.filter(([k]) => k === 'stream').length, 6)
  console.log(name, turn, JSON.stringify(log))
}
