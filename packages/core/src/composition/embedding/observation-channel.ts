import { normalizeModelFailure } from '../../errors/failure.ts'
import { compositionPolicy } from '../../internal/rust-host/composition.ts'
import type { SafeErrorRecord } from '../../observation/event.ts'
export function safeEmbeddingFailure(error: unknown): SafeErrorRecord {
  const { code, status } = normalizeModelFailure(error)
  return Object.freeze(compositionPolicy<SafeErrorRecord>('embeddingSafeFailure', { code, status }))
}
