import { expect, it } from 'vitest'
import { runCallbacks, type Boundary } from '../../../packages/core/src/internal/rust-host/host-callbacks.ts'
import { sessionBinding } from '../../../packages/core/src/internal/rust-host/session-bindings.ts'
import { agentPolicy } from '../../../packages/core/src/internal/rust-host/agent-policy.ts'

function fixture(k: string, args: unknown[], ticket: unknown, signal: boolean) {
  const controller = new AbortController()
  const replies: unknown[] = []
  function run(callback: (...a: never[]) => unknown, response: Boundary<string, Error>) {
    return runCallbacks<string, Error>({ action: { op: 'callUser', key: k, args }, ticket, signal }, controller.signal,
      { [k]: callback }, receipt => { replies.push(receipt); return response }, cause => cause)
  }
  return { controller, run, replies }
}

it('releases a cancelled worker before rethrowing its original rejection', async () => {
  const { controller, run, replies } = fixture('cancel', [2], { cancel: 5 }, false)
  const failure = new Error('cancel failed')
  await expect(run(async target => {
    expect(target).toBe(2)
    controller.abort()
    throw failure
  }, { action: { op: 'throw', key: 'original' }, checkAbort: false })).rejects.toBe(failure)
  expect(replies).toEqual([{ ticket: { cancel: 5 },
      reply: { key: 'cancel', value: { failed: true, aborted: true, value: undefined } } }])
})

it('reports failed wait before rejecting, even when a callback throws undefined', async () => {
  const { run, replies } = fixture('wait', [[2], null], { wait: 4 }, true)
  await expect(run(() => Promise.reject(undefined),
    { action: { op: 'throw', key: 'original' }, checkAbort: false })).rejects.toBeUndefined()
  expect(replies).toEqual([{ ticket: { wait: 4 },
      reply: { key: 'wait', value: { failed: true, aborted: false, value: undefined } } }])
})

it('preserves the Rust result of a cancelled setup only when explicitly directed', async () => {
  for (const preserve of [true, false]) {
    const { controller, run, replies } = fixture('prepare', [[1]], { prepare: 3 }, true)
    const reason = new Error('stop')
    const result = run(async (_, signal) => {
      expect(signal).toBe(controller.signal)
      controller.abort(reason)
      throw reason
    }, { action: { op: 'finish', value: 'released' }, checkAbort: !preserve })
    if (preserve) await expect(result).resolves.toBe('released')
    else await expect(result).rejects.toBe(reason)
    expect(replies).toEqual([{ ticket: { prepare: 3 },
      reply: { key: 'prepare', value: { failed: true, aborted: true, value: undefined } } }])
  }
})

it('keeps real completions ahead of steering and delivery behind an outstanding transport', () => {
  const parked = (source: string, pending?: string, aborted = false) =>
    sessionBinding({ drive: { claim: { source, pending, aborted } } })
  expect(parked('interrupt', 'resume')).toBe('keep')
  expect(parked('abort', 'resume', true)).toBe('keep')
  expect(parked('interrupt', 'waitTimer', true)).toBe('keep')
  expect(parked('interrupt', 'waitTimer')).toBe('interrupt')
  expect(parked('abort', 'waitTimer', true)).toBe('abort')
  expect(parked('timer', 'resume')).toBe('keep')
  expect(parked('timer', 'waitTimer')).toBe('keep')
  expect(parked('timer')).toBe('timer')
  expect(agentPolicy('teamPortPeerStart', { capability: 'linked', pending: true, draining: true })).toBe('wait')
  expect(agentPolicy('teamPortPeerStart', { pending: true, draining: false })).toBe('retired')
})
