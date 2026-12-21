import { expect, it } from 'vitest'
import { runA2AExecution } from '../../packages/a2a/src/server/execution-host.ts'
import fixture from '../fixtures/parity/a2a/executor-lifecycle.json'

it.each(fixture)('replays A2A executor lifecycle on $mode', async ({ mode, trace, error }) => {
  const visited: string[] = []
  const failure = new Error('recorded error')
  let acquired = false
  let reported: unknown
  await runA2AExecution(new Map<string, () => unknown>([
    ['acquire', () => {
      visited.push('access', 'budget', 'acquire')
      if (mode === 'acquire') throw failure
      acquired = true
    }],
    ['publishWorking', () => { visited.push('publishWorking'); if (mode === 'publish') throw failure }],
    ['runSession', () => {
      visited.push('runSession')
      if (mode === 'run' || mode === 'canceled') throw failure
    }],
    ['taskAborted', () => mode === 'canceled'],
    ['taskCanceled', () => mode === 'canceled'],
    ['succeed', () => { visited.push('succeed') }],
    ['abort', () => { visited.push('abort') }],
    ['release', () => { visited.push('dispose'); if (acquired) visited.push('release') }],
  ]), new Map([
    ['fail', (reason: unknown) => { expect(reason).toBe(failure); visited.push('fail') }],
    ['reportError', reason => { reported = reason; visited.push('reportError') }],
    ['publishFailure', reason => { expect(reason).toBe(reported); visited.push('publishFailure') }],
  ]))
  expect(visited).toEqual(trace)
  expect(reported).toBe(error === null ? undefined : failure)
})
