import { requireRustRuntime } from '../internal/rust-runtime/index.ts'
import { EmbeddingError } from './errors.ts'
import type { PreparedEmbeddingCall } from './adapter.ts'
import type { EmbeddingCapability } from './catalog.ts'
import type { EmbeddingProfile, EmbeddingSpaceId } from './profile.ts'
import type { EmbeddingPurpose } from './purpose.ts'
import type { EmbeddingBatchRequest, EmbeddingItem, EmbeddingTruncation } from './request.ts'
import type { EmbeddingBatchResult } from './result.ts'
import { validateResult } from './result-transport.ts'
import { scanEmptyInput, scanOversizeInput } from './item-scan.ts'
/**
 * One `Logical_Call` as it stands just before the first dispatch.
 *
 * Deliberately NOT an {@link EmbeddingBatchRequest}: validation runs once per
 * logical call, over ALL items, before any batch exists.
 */
export interface PreDispatchRequest {
  readonly purpose: EmbeddingPurpose;
  /** Every item of the logical call, in input order. */
  readonly items: readonly EmbeddingItem[];
  /** Caller-requested width; absent means the model default. */
  readonly dimensions?: number;
  /** Resolved truncation preference. */
  readonly truncation: EmbeddingTruncation;
  /** Space the caller demands; incompatibility is a rejection. */
  readonly expectedSpace?: EmbeddingSpaceId;
  /**
   * The profile behind {@link expectedSpace}, when the caller has it.
   *
   * Present ⇒ compatibility is decided by {@link isSpaceCompatible}; absent ⇒ by
   * canonical `Space_Id` equality. Both answer the same question, since the
   * `Space_Id` is derived from exactly the components that decide compatibility.
   */
  readonly expectedProfile?: EmbeddingProfile;
  /**
   * Whether the route has a truncation parameter at all.
   *
   * `'unsupported'` is the route positively stating the provider exposes no such
   * parameter, which is the only state that rejects `truncation: 'allow'`.
   * `'unknown'` never rejects.
   */
  readonly truncationSupport?: EmbeddingCapability<boolean>;
}

const hooks = { EmbeddingError, scanEmptyInput, scanOversizeInput }
/**
 * Validates one `Logical_Call` against the SAME `PreparedEmbeddingCall` that will
 * dispatch it, BEFORE any `Physical_Batch` goes out.
 *
 * Every rejection here happens with 0 `Provider_Attempt`. Checks run cheapest
 * first, so a malformed request never pays for token estimation.
 *
 * @param request - the logical call as resolved from the caller.
 * @param prepared - the generation whose metadata, profile and limits will be used.
 * @throws EmbeddingError with a code from `EMBEDDING_ERROR_CODES` on any violation.
 */
export function validatePreDispatch(request: PreDispatchRequest, prepared: PreparedEmbeddingCall): void {
  return requireRustRuntime().coreJsGlue('embeddingValidation', ['preDispatch', request, prepared, hooks]) as void
}
/**
 * Validates one `Provider_Attempt`'s response against the batch that produced it.
 *
 * Order is fixed — count, indexes, values, width, truncation reports — so the
 * SAME malformed response yields the SAME code across providers, which is what
 * lets one contract-test suite run against all of them. Nothing here infers or
 * repairs: a response that breaks the contract is a protocol error.
 *
 * @param batch - the physical batch that was dispatched.
 * @param result - what the adapter parsed out of exactly one provider attempt.
 * @throws EmbeddingError with a vector- or response-level code on any violation.
 */
export function validateBatchResult(batch: EmbeddingBatchRequest, result: EmbeddingBatchResult): void {
  validateResult(batch, result)
}
