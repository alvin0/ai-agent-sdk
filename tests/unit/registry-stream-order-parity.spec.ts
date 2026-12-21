import { expect, it } from 'vitest'
import { createRegistryStream } from '../../packages/core/src/runtime/registry-dispatch.ts'
import type { StreamChunk } from '../../packages/core/src/stream/chunk.ts'
import recording from '../fixtures/parity/runtime/registry-stream-order.json'

it.each(recording)('defers the middleware chain and preserves thrown values with failure=$failure', async row => {
  const trace: string[] = []
  const sentinel = { fixture: 'middleware throw' }
  const chain = new Proxy([
    (_options: unknown, inner: () => AsyncIterable<StreamChunk>) => {
      trace.push('outer')
      if (row.failure) throw sentinel
      return inner()
    },
    undefined,
    () => {
      trace.push('inner')
      return (async function* (): AsyncIterable<StreamChunk> {
        yield { type: 'text-delta', index: 0, text: 'fixture' }
      })()
    },
  ], {
    get(target, key, receiver) {
      trace.push(String(key))
      return Reflect.get(target, key, receiver)
    },
  })
  type Arguments = Parameters<typeof createRegistryStream>
  const host = { get chain() { trace.push('chain'); return chain } } as unknown as Arguments[3]
  const stream = createRegistryStream({} as Arguments[0], {} as Arguments[1], () => {}, host)
  expect(trace).toEqual(row.before)
  const chunks: StreamChunk[] = []
  let actual: unknown
  try {
    for await (const chunk of stream) chunks.push(chunk)
    actual = chunks
  } catch (error) {
    actual = { sameError: error === sentinel }
  }
  expect(trace).toEqual(row.trace)
  expect(actual).toEqual(row.result)
})
