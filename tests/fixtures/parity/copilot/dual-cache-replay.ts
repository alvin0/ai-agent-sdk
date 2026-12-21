import { adapterDualProtocol, COPILOT_DEFAULT_DIALECT } from '../../../../packages/provider-copilot/src/dual-protocol.ts'
import type { ProtocolRequest } from '@alvin0/ai-agent-sdk-provider-http'

export function recordDualCache() {
  const trace: unknown[] = []
  const marker = Symbol.for('@alvin0/ai-agent-sdk/provider-http-codec')
  const protocol = (id: string) => ({
    id,
    get defaultDialect() { trace.push([id, 'defaults']); return { from: id } },
    endpointPath(_request: unknown, dialect: unknown) { trace.push([this.id, 'path', dialect]); return '/' + id },
    serialize(_request: unknown, dialect: unknown) { trace.push([this.id, 'serialize', dialect]); return {} },
    translate: Object.defineProperty(async function* () {}, marker, { value: { id } }),
  })
  let endpoint: 'responses' | 'chat-completions' = 'responses'
  const composite = adapterDualProtocol({
    responses: protocol('responses') as never,
    chat: protocol('chat') as never,
    router: {
      decide(model) { trace.push(['decide', model]); return { model, endpoint, source: 'default', protocolId: endpoint } },
      learn() {}, snapshot: () => [],
    },
    onDecision(decision) { trace.push(['observed', decision.endpoint]) },
  })
  const request = { model: { id: 'fixture' } } as ProtocolRequest
  const dialect = { ...COPILOT_DEFAULT_DIALECT, reasoningSummary: 'none' as const }
  composite.endpointPath(request, dialect)
  composite.serialize(request, dialect)
  const selector = Object.getOwnPropertyDescriptor(composite.translate, marker)?.value
  trace.push(['codec', selector(request, dialect)])
  endpoint = 'chat-completions'
  composite.endpointPath(request, dialect)
  composite.serialize(request, dialect)
  trace.push(['codec', selector(request, dialect)])
  return trace
}
