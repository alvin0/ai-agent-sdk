import { expect, it } from 'vitest'
import { runBatchesWithConcurrency } from '../../../packages/core/src/composition/embedding/limiter.ts'

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((done, fail) => {
    resolve = done
    reject = fail
  })
  return { promise, resolve, reject }
}

function tick(): Promise<void> {
  return new Promise(resolve => setImmediate(resolve))
}

function sourceOf(next: () => Promise<IteratorResult<number>>, close: () => Promise<IteratorResult<number>>) {
  return { [Symbol.asyncIterator]: () => ({ next, return: close }) }
}

it.each([undefined, { kind: 'first' }])('preserves the first pull failure and waits for started work', async error => {
  const pendingPull = deferred<IteratorResult<number>>()
  const pendingBatch = deferred<void>()
  const started = deferred<void>()
  const pulled = deferred<void>()
  let pulls = 0
  const trace: Array<string | number> = []
  const source = sourceOf(() => {
    if (pulls++ === 0) return Promise.resolve({ done: false, value: 42 })
    pulled.resolve()
    return pendingPull.promise
  }, () => {
    trace.push('close')
    throw new Error('cleanup failure')
  })
  const completion = runBatchesWithConcurrency(source, (batch, ordinal) => {
    trace.push(batch, ordinal)
    started.resolve()
    return pendingBatch.promise
  }, { concurrency: 2 })
  const result = completion.then(() => { throw new Error('expected a failure') }, cause => cause)
  await Promise.all([started.promise, pulled.promise])
  pendingPull.reject(error)
  await tick()
  expect(trace).toEqual([42, 0])
  pendingBatch.reject(new Error('a later batch failure'))
  expect(await result).toBe(error)
  expect(trace).toEqual([42, 0, 'close'])
})

it('reads cancellation before failure after a pull and skips the discarded result getters', async () => {
  const pendingPull = deferred<IteratorResult<number>>()
  const pendingBatch = deferred<void>()
  const started = deferred<void>()
  const pulled = deferred<void>()
  let pulls = 0
  let aborted = false
  const trace: string[] = []
  const signal = { get aborted() { if (aborted) trace.push('abort'); return aborted } } as AbortSignal
  const source = sourceOf(() => {
    if (pulls++ === 0) return Promise.resolve({ done: false, value: 1 })
    pulled.resolve()
    return pendingPull.promise
  }, async () => { trace.push('close'); return { done: true, value: undefined } })
  const error = { kind: 'worker' }
  const completion = runBatchesWithConcurrency(source, () => {
    started.resolve()
    return pendingBatch.promise
  }, { concurrency: 2, signal })
  const result = completion.then(() => { throw new Error('expected a failure') }, cause => cause)
  await Promise.all([started.promise, pulled.promise])
  pendingBatch.reject(error)
  await tick()
  aborted = true
  pendingPull.resolve({
    get done() { trace.push('done'); return false as const },
    get value() { trace.push('value'); return 2 },
  })
  expect(await result).toBe(error)
  expect(trace).toEqual(['abort', 'close'])
})

it('rechecks a skipped locked pull and observes natural exhaustion on recovery', async () => {
  let reads = 0
  const signal = { get aborted() { return ++reads === 2 } } as AbortSignal
  const started: Array<readonly [number, number]> = []
  const result = await runBatchesWithConcurrency([24], (batch, ordinal) => {
    started.push([batch, ordinal])
  }, { concurrency: 1, signal })
  expect(result).toEqual({ started: 1, aborted: false })
  expect(started).toEqual([[24, 0]])
  expect(reads).toBe(9)
})

it('leaves other workers running when a signal getter rejects a worker', async () => {
  const error = { kind: 'abort getter' }
  const signal = { get aborted() { if (++reads === 2) throw error; return false } } as AbortSignal
  let reads = 0
  let pulls = 0
  const started: Array<readonly [number, number]> = []
  const gate = deferred<void>()
  const exhausted = deferred<void>()
  const source = sourceOf(async () => {
    if (++pulls <= 2) return { done: false, value: pulls }
    exhausted.resolve()
    return { done: true, value: undefined }
  }, () => { throw new Error('iterator closed unexpectedly') })
  const completion = runBatchesWithConcurrency(source, (batch, ordinal) => {
    started.push([batch, ordinal])
    return ordinal === 0 ? gate.promise : undefined
  }, { concurrency: 2, signal })
  await expect(completion).rejects.toBe(error)
  gate.resolve()
  await exhausted.promise
  await tick()
  expect(started).toEqual([[1, 0], [2, 1]])
})
