// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

import type { ResolvedRetryPolicy } from '../../contract/retry-policy.ts'
import type { EmbeddingAdapter } from '../../embedding/adapter.ts'
import type { EmbeddingModelOptions } from '../../embedding/handle.ts'
import type { ObservationResource } from '../../observation/event.ts'
import type { ObservationPort } from '../../observation/port.ts'
import type { ModelInvocationContext } from '../../observation/report.ts'
import type { OperationLease, OperationOptions } from '../lifecycle/types.ts'
export interface EmbeddingOperationScheduler {
  execute<T>(kind: 'embedding-call', options: OperationOptions, work: (lease: OperationLease) => Promise<T>): Promise<T>;
}

export interface EmbeddingFallbackDeclaration {
  readonly model: string;
  readonly compatibilityIdentity: string;
}

export interface EmbeddingHandleOptions extends EmbeddingModelOptions {
  readonly compatibilityIdentity?: string;
  readonly fallback?: readonly EmbeddingFallbackDeclaration[];
}

export interface EmbeddingHandleDependencies {
  readonly operations: EmbeddingOperationScheduler;
  readonly adapter: Pick<EmbeddingAdapter, 'prepareEmbeddingCall'>;
  readonly options: EmbeddingHandleOptions;
  readonly retryPolicy?: ResolvedRetryPolicy;
  readonly context?: ModelInvocationContext;
  readonly observation?: ObservationPort;
  readonly resource?: ObservationResource;
}
