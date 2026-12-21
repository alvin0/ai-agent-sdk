import { expect, it, vi } from 'vitest'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { RuntimeObservationPort } from '../../../packages/core/src/composition/observation/port.ts'
import { beginEmbeddingCallObservation } from '../../../packages/core/src/composition/embedding/observation.ts'
import { requireCompositionRuntime } from '../../../packages/core/src/internal/rust-host/composition.ts'

function setup() {
  const platform = createRuntimePlatform()
  const resource = createRuntimeResource(undefined, platform)
  const port = new RuntimeObservationPort(resource, [], { platform, resources: new RuntimeResources(platform) }, {})
  const start = () => beginEmbeddingCallObservation({
    route: 'fixture', model: 'test', purpose: 'retrieval-document', itemCount: 2,
  }, { observation: port, resource })
  return { start, port }
}
const batch = { batchIndex: 0, itemCount: 2, byteCount: 6, estimatedTokens: 2 }
const terminal = { status: 'success' as const, cacheHits: 0, providerAttempts: 0 }

it('submits one ordered local embedding packet with distinct child spans', () => {
  const { start, port } = setup()
  const capture = vi.spyOn(requireCompositionRuntime().CompositionQueue.prototype, 'captureLocal')
  try {
    const call = start()
    const a = call.beginBatch(batch)
    const b = call.beginBatch({ ...batch, batchIndex: 1 })
    b.end('success')
    b.end('error', new Error('ignored duplicate'))
    a.end('success')
    call.end(terminal)
    expect(capture).toHaveBeenCalledTimes(1)
    expect(capture.mock.results[0]?.value).not.toBe('')
    const events = port.diagnostics().events
    expect(events.map(event => event.sequence)).toEqual([1, 2, 3, 4, 5, 6])
    expect(events.map(event => event.correlation.spanId)).toEqual([
      call.context?.correlation?.spanId, a.context?.correlation?.spanId, b.context?.correlation?.spanId,
      b.context?.correlation?.spanId, a.context?.correlation?.spanId, call.context?.correlation?.spanId,
    ])
    expect(a.context?.correlation?.spanId).not.toEqual(b.context?.correlation?.spanId)
    expect(events[1]?.correlation.parentSpanId).toEqual(events[0]?.correlation.spanId)
  } finally { capture.mockRestore() }
})

it('flushes local work on health, snapshot, interleaving and error capture', () => {
  const { start, port } = setup()
  const call = start()
  expect(port.health().accepted).toBe(1)
  const a = call.beginBatch(batch)
  expect(port.diagnostics().events).toHaveLength(2)
  const other = start()
  a.end('error', new Error('private marker'))
  other.end(terminal)
  call.end({ ...terminal, status: 'error', error: new Error('private marker') })
  const events = port.diagnostics().events
  expect(events.map(event => event.phase)).toEqual(['start', 'start', 'start', 'end', 'end', 'end'])
  expect(JSON.stringify(events)).not.toContain('private marker')
  expect(events[3]?.data['status']).toBe('error')
})

it('reads text for validation and then for the captured value, ignoring serialization hooks', async () => {
  const { captureEmbeddingItems } = await import('../../../packages/core/src/composition/embedding/input-transport.ts')
  let reads = 0
  const part = { type: 'text', get text() { return String(++reads) }, toJSON() { throw new Error('unexpected') } }
  expect(captureEmbeddingItems([[part]])[0]?.contentParts).toEqual([{ type: 'text', text: '2' }])
  expect(reads).toBe(2)
})

it('closes the inner and outer iterators when content part admission fails', async () => {
  const { captureEmbeddingItems } = await import('../../../packages/core/src/composition/embedding/input-transport.ts')
  const closed: string[] = []
  const parts = Object.assign([], { *[Symbol.iterator]() {
    try { yield { type: 'text', text: 12 } } finally { closed.push('parts') }
  } })
  const items = Object.assign([], { *[Symbol.iterator]() {
    try { yield parts } finally { closed.push('items') }
  } })
  expect(() => captureEmbeddingItems(items)).toThrow(/content parts/)
  expect(closed).toEqual(['parts', 'items'])
})
