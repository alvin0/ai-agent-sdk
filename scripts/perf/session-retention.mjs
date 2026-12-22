// node --expose-gc scripts/perf/session-retention.mjs native|wasm [archive]
import assert from 'node:assert/strict'
import { setImmediate } from 'node:timers/promises'
import { loadSdk } from './p1-agent-ab.mts'
import { driveFrame } from "../../packages/core/src/internal/rust-host/drive-frame.ts"

const [, , backend, archive] = process.argv
assert(global.gc)
let drive
await loadSdk(backend, binding => {
  drive = binding.coreJsGlue('sessionFlow', [{
    driveFrame, freezePacket: value => value, checkRunPublication() {},
    expireReleaseActive() {}, expireReleaseEffects() {},
  }])
  return binding
}, archive)

function abandon(stage) {
  const pending = new Promise(() => {})
  const owner = { pending }
  const signal = new AbortController().signal
  const effects = { pending, close: () => stage === 'close' ? pending : undefined }
  const state = { active: {} }
  const run = () => stage === 'run' ? pending : { response: { outcome: 'ok' } }
  state.active.done = drive({}, 'finishDrive', owner, state, effects, signal, {}, run)
  return [owner, state, effects, signal, pending, state.active.done].map(x => new WeakRef(x))
}
for (const stage of ['run', 'close', 'complete']) {
  const refs = Array.from({ length: 16 }, () => abandon(stage)).flat()
  for (let i = 0; i < 12; i++) {
    await setImmediate()
    global.gc()
  }
  const live = refs.filter(ref => ref.deref()).length
  console.log(backend, stage, live, 'of', refs.length, 'retained')
  if (live) process.exitCode = 1
}
