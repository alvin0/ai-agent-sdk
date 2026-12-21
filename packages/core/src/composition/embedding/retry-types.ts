// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

import type { ResolvedRetryPolicy } from '../../contract/retry-policy.ts'
import type { EmbeddingError } from '../../embedding/errors.ts'
import type { EmbeddingBatchRequest } from '../../embedding/request.ts'
import type { EmbeddingBatchResult, EmbeddingVector, EmbeddingWarning } from '../../embedding/result.ts'
import type { ModelInvocationContext } from '../../observation/report.ts'
import type { DispatchState } from '../../observation/usage.ts'
export type BatchState = {
  readonly phase: 'pending';
} | {
  readonly phase: 'in-flight';
  readonly attempt: number;
} | {
  readonly phase: 'succeeded';
  readonly vectors: readonly EmbeddingVector[];
} | {
  readonly phase: 'failed';
  readonly error: EmbeddingError;
  readonly retryable: boolean;
  readonly dispatch: DispatchState;
}

export interface EmbeddingRetryAttempt {
  readonly provider: string;
  readonly model: string;
  readonly batchIndex: number;
  readonly attempt: number;
  readonly maxRetries: number | undefined;
  readonly failureCode: string;
  readonly dispatch: DispatchState;
  readonly delayMs: number;
}

export interface EmbeddingAttemptRecord {
  readonly attempt: number;
  readonly outcome: 'success' | 'failure';
  readonly dispatch: DispatchState;
  readonly failureCode?: string;
}

export interface EmbeddingBatchOutcome {
  readonly batchIndex: number;
  readonly itemIndexes: readonly number[];
  readonly state: BatchState;
  readonly attempts: number;
  readonly attemptRecords: readonly EmbeddingAttemptRecord[];
  readonly usage?: unknown;
  readonly providerRequestId?: string;
  readonly warnings: readonly EmbeddingWarning[];
}

export interface EmbeddingBatchDispatcher {
  embedBatch(batch: EmbeddingBatchRequest, context?: ModelInvocationContext): Promise<EmbeddingBatchResult>;
}

export interface EmbeddingRetryOptions {
  readonly policy?: ResolvedRetryPolicy;
  readonly random?: () => number;
  readonly signal?: AbortSignal;
  readonly context?: ModelInvocationContext;
  readonly onRetry?: (attempt: EmbeddingRetryAttempt) => void;
  readonly sleep?: (delayMs: number, signal?: AbortSignal) => Promise<boolean>;
}

export interface EmbeddingRetryLedger {
  dispatch(batchIndex: number, request: EmbeddingBatchRequest, context?: ModelInvocationContext): Promise<EmbeddingBatchOutcome>;
  stateOf(batchIndex: number): BatchState;
  states(): ReadonlyMap<number, BatchState>;
}
