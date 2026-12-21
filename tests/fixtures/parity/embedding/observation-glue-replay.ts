import { beginEmbeddingCallObservation } from '../../../../packages/core/src/composition/embedding/observation.ts'
import { createCoreSpan, type ObservationPort } from '../../../../packages/core/src/observation/port.ts'

export async function recordEmbeddingObservation(): Promise<unknown> {
  const events: unknown[] = []
  const endings: unknown[] = []
  const observation: ObservationPort = {
    mode: 'operational',
    openSpan(input) {
      const span = createCoreSpan(input)
      return { ...span, end(status, at, monotonic) {
        endings.push([input.name, status])
        return span.end(status, at, monotonic)
      } }
    },
    capture(event) {
      events.push([event.name, event.phase, event.sequence])
      return { eventId: event.eventId, status: 'accepted', boundary: 'none', durable: false }
    },
  }
  const call = beginEmbeddingCallObservation({ route: 'fixture', model: 'model', purpose: 'retrieval-query', itemCount: 1 }, { observation })
  const batch = call.beginBatch({ batchIndex: 0, itemCount: 1, byteCount: 3, estimatedTokens: 2 })
  const attempt = await batch.context!.startProviderAttempt!({ provider: 'fixture', model: 'model', method: 'POST', origin: 'https://example.test' })
  const terminal = { status: 'success', dispatchState: 'sent', reported: { inputTokens: 2, totalTokens: 2 } } as const
  const report = attempt.end(terminal)
  const sameReport = report === attempt.end(terminal)
  batch.end('success')
  batch.end('error')
  call.end({ status: 'success', cacheHits: 0, providerAttempts: 1 })
  return { events, endings, attemptNumber: report.attemptNumber, reported: report.reported, sameReport }
}
