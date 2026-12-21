import { describe, expect, it, vi } from 'vitest'
import { bindLocalDiagnostics, captureLocalObservationEvents, localObservationWriter, retainLocalQueue } from '../../../packages/core/src/internal/rust-host/local-observation.ts'
import { createRuntimePlatform } from '../../../packages/core/src/platform/adapter.ts'
import { RuntimeResources } from '../../../packages/core/src/platform/resources.ts'
import { createRuntimeResource } from '../../../packages/core/src/composition/delivery/resource.ts'
import { RuntimeObservationPort, type RuntimeObservationPortOptions } from '../../../packages/core/src/composition/observation/port.ts'
import { event } from './delivery-fixtures.ts'

function fixture(options: RuntimeObservationPortOptions = {}, resource = createRuntimeResource(undefined, createRuntimePlatform())) {
  const platform = createRuntimePlatform()
  return new RuntimeObservationPort(resource, [], { platform, resources: new RuntimeResources(platform) }, options)
}

describe('local privacy and delivery', () => {
  for (const content of ['none', 'metadata'] as const) {
    it(`shares receipts, bytes, FIFO and closure with ordinary ${content} capture`, () => {
      const options = { content, diagnosticMaxEvents: 2 }
      const port = fixture(options), control = fixture(options, port.diagnostics().resource)
      const batch = [1, 2, 3].map(sequence => ({ ...event('local', sequence),
        data: { prompt: 'HIDDEN_PRIVATE_TEXT~%', count: sequence, status: 'success' } }))
      const receipts = captureLocalObservationEvents(port, batch)
      expect(receipts).toEqual(batch.map(row => control.capture(row)))
      const snapshot = port.diagnostics()
      expect(snapshot).toEqual(control.diagnostics())
      expect(snapshot.evictedEvents).toBe(1)
      expect(JSON.stringify(snapshot)).not.toContain('HIDDEN_PRIVATE_TEXT~%')
      expect(Object.isFrozen(snapshot.events[0]?.data)).toBe(true)
      const last = event('local', 4)
      expect(port.capture(last)).toEqual(control.capture(last))
      expect(port.diagnostics().events[0]).toBe(snapshot.events[1])
      expect(port.diagnostics()).toEqual(control.diagnostics())
      port.stopAdmission()
      control.stopAdmission()
      expect(captureLocalObservationEvents(port, [last])).toEqual([control.capture(last)])
      port.seal()
      control.seal()
      expect(port.diagnostics()).toEqual(control.diagnostics())
    })
  }
  it('declines an unsupported packet atomically and leaves processors in control', () => {
    const port = fixture()
    const good = event()
    expect(captureLocalObservationEvents(port, [good, { ...good, occurredAt: 'bad' }])).toBeUndefined()
    expect(port.health().accepted).toBe(0)
    const callbacks = fixture({ processors: [{ id: 'identity', transform: input => input }] })
    expect(captureLocalObservationEvents(callbacks, [good])).toBeUndefined()
    expect(callbacks.health().accepted).toBe(0)
  })
})

it('submits all local events to one queue entry', () => {
  const store = { content: 'metadata' as const }, owner = {}
  const captureLocal = vi.fn((packet: string) => {
    const rows = JSON.parse(packet) as { eventId: string }[]
    return JSON.stringify(rows.map(({ eventId }) => ({ eventId, status: 'accepted', durable: false, boundary: 'none' })))
  })
  retainLocalQueue(store, { apply: () => 'null', captureLocal })
  const resource = createRuntimeResource(undefined, createRuntimePlatform())
  expect(bindLocalDiagnostics(owner, store, resource, {})).toBeDefined()
  const events = Array.from({ length: 64 }, (_, index) => event('batch', index + 1))
  const receipts = captureLocalObservationEvents(owner, events)
  expect(receipts?.map(row => row.eventId)).toEqual(events.map(row => row.eventId))
  expect(captureLocal).toHaveBeenCalledTimes(1)
})

it('declines a sealed local queue and installs one flush guard on a writable queue', () => {
  for (const sealed of [true, false]) {
    const store = { content: 'metadata' as const }, owner = {}
    const apply = () => 'null'
    const queue = { apply, captureLocal: () => '[]' }
    if (sealed) Object.seal(queue)
    retainLocalQueue(store, queue)
    expect(bindLocalDiagnostics(owner, store, createRuntimeResource(undefined, createRuntimePlatform()), {})).toBeDefined()
    const send = vi.fn()
    const writer = localObservationWriter(owner, send)
    if (sealed) {
      expect(writer).toBeUndefined()
      expect(queue.apply).toBe(apply)
      continue
    }
    const guarded = queue.apply
    expect(guarded).not.toBe(apply)
    expect(localObservationWriter(owner, send)).toBeDefined()
    expect(queue.apply).toBe(guarded)
    writer!.reserve()
    queue.apply()
    expect(send).toHaveBeenCalledOnce()
    writer!.release()
  }
})
