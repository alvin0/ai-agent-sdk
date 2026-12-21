import { execFileSync } from 'node:child_process'
import { it } from 'vitest'

it('exposes baseline cancellation errors before installing a carrier', () => {
  execFileSync(process.execPath, ['--input-type=module', '-e', `
    import assert from 'node:assert/strict'
    import { StreamAbortError, StreamAbortRace, nextValueWithAbort } from './packages/core/dist/agent/loop/turn/cancellation.js'
    const AbortRace = Object.getPrototypeOf(StreamAbortRace)
    const reason = Object.freeze({ source: 'caller' })
    const signal = AbortSignal.abort(reason)
    const check = e => e instanceof StreamAbortError && e.name === 'StreamAbortError'
      && e.message === 'model stream was aborted' && e.cause === reason
    await assert.rejects(new StreamAbortRace(signal).next(Promise.reject('late')), check)
    await assert.rejects(nextValueWithAbort(Promise.reject('late'), signal), check)
    await assert.rejects(new AbortRace(signal).next(Promise.resolve()), e => e === reason)
    await assert.rejects(new AbortRace(AbortSignal.abort(null)).next(Promise.resolve()), { message: 'operation aborted' })
    const controller = new AbortController()
    const read = new StreamAbortRace(controller.signal).next(new Promise(() => {}))
    controller.abort(reason)
    await assert.rejects(read, check)
  `], { stdio: 'pipe' })
})
