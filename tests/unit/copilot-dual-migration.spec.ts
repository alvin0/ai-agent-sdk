import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { adapterDualProtocol, COPILOT_DEFAULT_DIALECT, copilotDualProtocol } from '../../packages/provider-copilot/src/dual-protocol.ts'
import type { ProtocolRequest } from '../../packages/provider-http/src/index.ts'

it('replays dual protocol dispatch and observer failures', () => {
  const trace: unknown[] = []
  const stub = (id: string, defaultDialect: object) => ({
    id, defaultDialect, protocolHeaders: () => ({ accept: 'text/event-stream' }),
    endpointPath(_request: unknown, dialect: unknown) { trace.push([id, 'path', dialect]); return '/' + id },
    serialize(_request: unknown, dialect: unknown) { trace.push([id, 'body', dialect]); return {} },
    async *translate() {},
  })
  const protocol = copilotDualProtocol({
    responses: stub('responses', { reasoningSummary: 'detailed', messagePhase: false }) as never,
    chat: stub('chat', { path: '/chat', seed: true }) as never,
    router: {
      decide: model => ({ model, endpoint: model === 'responses' ? 'responses' : 'chat-completions',
        protocolId: model, source: 'default' }),
      learn() {}, snapshot: () => [],
    },
    onDecision(decision) { trace.push(decision); throw new Error('fixture observer') },
  })
  const dialect = { ...COPILOT_DEFAULT_DIALECT, reasoningSummary: 'none' as const }
  trace.push(protocol.protocolHeaders?.(dialect))
  for (const id of ['responses', 'chat']) {
    const request = { model: { id } } as ProtocolRequest
    protocol.endpointPath(request, dialect)
    protocol.serialize(request, dialect)
  }
  const fixture = new URL('../fixtures/parity/copilot/dual-protocol.json', import.meta.url)
  expect(trace).toEqual(JSON.parse(readFileSync(fixture, 'utf8')))
})

it('keeps detached adapter methods and observers scoped to their original router', () => {
  const calls: string[] = []
  const branch = (id: string) => ({
    id,
    defaultDialect: {},
    endpointPath() { return '/' + this.id },
    serialize() { return { id: this.id } },
    async *translate() {},
  })
  const adapter = (endpoint: 'responses' | 'chat-completions') => adapterDualProtocol({
    responses: branch('responses') as never,
    chat: branch('chat') as never,
    router: {
      decide: model => ({ model, endpoint, protocolId: endpoint, source: 'default' }),
      learn() {}, snapshot: () => [],
    },
    onDecision: decision => calls.push(endpoint + ':' + decision.model),
  })
  const left = adapter('responses')
  const right = adapter('chat-completions')
  expect(Object.isFrozen(left.defaultDialect)).toBe(true)
  expect(Object.isFrozen(right)).toBe(true)
  const request = { model: { id: 'both' } } as ProtocolRequest
  const { endpointPath, serialize } = left
  const dialect = left.defaultDialect
  expect(endpointPath(request, dialect)).toBe('/responses')
  expect(right.endpointPath(request, dialect)).toBe('/chat')
  expect(serialize(request, dialect)).toEqual({ id: 'responses' })
  expect(right.serialize(request, dialect)).toEqual({ id: 'chat' })
  expect(calls).toEqual(['responses:both', 'chat-completions:both'])
})
