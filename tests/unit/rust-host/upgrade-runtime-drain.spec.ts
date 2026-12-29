import { expect, it } from 'vitest'
import { RuntimeOperations } from '../../../packages/core/src/composition/lifecycle/operations.ts'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'

function gate() {
  const resources = new RuntimeResources(createRuntimePlatform())
  return new RuntimeOperations(resources)
}

it('locks admission before getters, finishes dispatch before sealing, and returns one close promise', async () => {
  const operations = gate()
  const first = operations.acquire('embedding-call')
  const second = operations.acquire('model-catalog')
  const trace: string[] = []
  let joined: ReturnType<typeof operations.beginClose> | undefined
  const ignored = {
    get signal(): AbortSignal { throw new Error('close reread signal') },
    get timeoutMs(): number { throw new Error('close reread timeout') },
  }
  first.signal.addEventListener('abort', () => {
    trace.push(operations.status)
    joined = operations.beginClose(ignored)
    first.settle()
    trace.push('settled')
  })
  second.signal.addEventListener('abort', () => trace.push('notified'))
  const pending = operations.beginClose({ timeoutMs: 1000, signal: AbortSignal.abort() })
  expect(pending).toBe(joined)
  expect(trace).toEqual(['closing', 'settled', 'notified'])
  expect(() => operations.acquire('agent-run', ignored)).toThrow(expect.objectContaining({ code: 'RUNTIME_CLOSING' }))
  const report = await pending
  expect(report.quiescenceEnd).toBe('caller-abort')
  expect(report.operations.filter(row => row.activeAtClose).map(row =>
    [row.kind, row.aborted, row.unsettled, Object.isFrozen(row)])).toEqual([
    ['model-catalog', 1, 1, true], ['embedding-call', 1, 0, true],
  ])
  expect(second.publish(() => trace.push('late'))).toBe(false)
  second.settle()
  operations.finishClose()
  expect(operations.activeCount).toBe(0)
})

it('reads each option once before scheduling work and preserves a caller rejection', async () => {
  const operations = gate()
  const signal = new AbortController().signal
  const trace: string[] = []
  const original = new Error('from callback')
  const result = operations.execute('embedding-call', {
    get signal() { trace.push('signal'); return signal },
    get timeoutMs() { trace.push('timeout'); return 1000 },
  }, async () => { trace.push('work'); throw original })
  trace.push('returned')
  await expect(result).rejects.toBe(original)
  expect(trace).toEqual(['signal', 'timeout', 'returned', 'work'])
  expect(operations.activeCount).toBe(0)
  await operations.beginClose({ timeoutMs: 1000 })
  operations.finishClose()
})
