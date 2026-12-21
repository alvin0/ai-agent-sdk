import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import { EmbeddingError } from './errors.ts'
import type { EmbeddingBatchRequest } from './request.ts'
import type { EmbeddingBatchResult } from './result.ts'

export function validateResult(batch: EmbeddingBatchRequest, result: EmbeddingBatchResult): void {
  requireRustRuntime().coreJsGlue('embeddingValidation', ['result', batch, EmbeddingError, result])
}
