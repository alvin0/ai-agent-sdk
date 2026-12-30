// A QuickJS handle belongs to the worker. Keep ownership through settlement
// and dispose each result (including a distinct promise value) exactly once.
import { parentPort, workerData } from 'node:worker_threads'
import { encodeGuestProjection, settledState } from './guest-json.mjs'

const LIMITS = workerData.limits
export const fail = (failure, message) => parentPort.postMessage({
  type: 'error', ...failure, message: String(message).slice(0, 512),
})

export function evaluator(vm, cpu, port, project) {
  function failWith(handle, setup) {
    if (!setup) project()
    const error = vm.dump(handle)
    handle.dispose()
    const reported = typeof error?.code === 'string' ? error.code.slice(0, 64) : ''
    fail({ stage: setup ? 'setup' : 'program', reported }, error?.message ?? error)
  }

  function report(state, program) {
    project()
    let encoded
    try { encoded = charged(() => encodeGuestProjection(vm, state.value, LIMITS.maxProjectionBytes)) }
    finally { if (state.value !== program) state.value.dispose() }
    if (Buffer.byteLength(encoded) > LIMITS.maxProjectionBytes) {
      fail({ stage: 'projection', reported: 'PROGRAM_PROJECTION_TOO_LARGE' },
        `result exceeds ${LIMITS.maxProjectionBytes} bytes`)
    } else parentPort.postMessage({ type: 'result', value: JSON.parse(encoded) })
  }

  function finishValue(state, program, setup) {
    if (!setup) report(state, program)
    else if (state.value !== program) state.value.dispose()
  }


  // Blocking evaluation already runs under one CPU interval. Queue waits
  // must stay outside the CPU clock, including during deferred settlement.
  const charged = port.ready ? cpu.run : work => work()
  function finish(program, setup) {
    const state = charged(() => settledState(vm, program, setup))
    if (state.type === 'fulfilled') {
      finishValue(state, program, setup)
      return true
    }
    if (state.type === 'rejected') { failWith(state.error, setup); return false }
    if (!port.ready?.()) {
      fail({ stage: setup ? 'setup' : 'program', pending: true }, '')
      return false
    }
  }
  function start(source, setup) {
    const evaluated = vm.evalCode(source, setup ? 'prelude.js' : 'program.js', { type: 'global' })
    if (evaluated.error) { failWith(evaluated.error, setup); return }
    return evaluated.value
  }
  if (!port.ready) return (source, setup) => cpu.run(() => {
    const program = start(source, setup)
    if (!program) return false
    try { return finish(program, setup) } finally { program.dispose() }
  })
  return async (source, setup) => {
    const program = cpu.run(() => start(source, setup))
    if (!program) return false
    try {
      for (;;) {
        const settled = finish(program, setup)
        if (settled !== undefined) return settled
        await port.receiveReply()
      }
    } finally { program.dispose() }
  }
}
