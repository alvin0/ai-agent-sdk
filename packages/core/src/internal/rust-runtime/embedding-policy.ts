// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

import type { EmbeddingUsageReport } from '../../embedding/usage.ts'
export interface EmbeddingBatchPacket {
  readonly batchIndex: number;
  readonly start: number;
  readonly end: number;
  readonly bytes: number;
  readonly estimatedTokens: number | string;
}

export interface EmbeddingOutputPacket {
  readonly runs: readonly (readonly [number, number] | readonly [number, number, number])[];
  readonly batches: readonly number[];
  readonly usage: EmbeddingUsageReport;
  readonly usageWarnings: readonly {
    readonly batch: number;
    readonly code: number;
  }[];
}

export interface EmbeddingTaskFault {
  readonly code?: string;
  readonly message: string;
  readonly itemIndexes?: number[];
  readonly embeddingFault?: string;
}

export interface EmbeddingBatchCredit {
  readonly items: number;
  readonly tokens: number;
  readonly bytes: number;
}

export interface EmbeddingBatchPlanner {
  offer(tokens: number, bytes: number): boolean;
  totals(closed: boolean): Float64Array;
  offerWithCredit?(credit: EmbeddingBatchCredit, nextTokens: number, nextBytes: number): Float64Array;
  finishCredit?(credit: EmbeddingBatchCredit): Float64Array;
  free?(): void;
}

export interface EmbeddingActivation {
  canSetup(): boolean;
  canDispose(): boolean;
  seal(): void;
  commit(): void;
  beginCleanup(): number;
  free?(): void;
}

export interface EmbeddingHandleCache {
  touch(id: number): number;
  clear(): void;
  free?(): void;
}

export interface EmbeddingTopology {
  resolve(route: number, model: number): number;
  conflict(route: number, owner: number, models: Uint32Array): number;
  free?(): void;
}

export interface EmbeddingLimiter {
  step(phase: number, observed: boolean): boolean;
  dispatch(aborted: boolean): number;
  finish(): number;
  readonly started: number;
  free?(): void;
}

export interface EmbeddingPolicyBindings {
  readonly EmbeddingFlow: new () => {
    recover(packet: string): string;
    skip(id: number): string;
    check(words: string | Float64Array | Uint32Array): string;
    packed?(): boolean;
    start(packet: string, bytes: string | Float64Array | Uint32Array): string;
    poll(aborted: boolean): string;
    lengths(words: string | Float64Array | Uint32Array): string;
    measured(words: string | Float64Array | Uint32Array): string;
    read(packet: string, words: string | Float64Array | Uint32Array): string;
    sent(id: number, words: string | Float64Array | Uint32Array): string;
    failed(id: number, code: string, words: string | Float64Array | Uint32Array): string;
    fault(id?: number): string;
    drawn(id: number, value: number): string;
    waited(id: number, value: number, aborted: boolean): string;
    written(id: number): string;
    usage(words: string | Float64Array | Uint32Array): string;
    free?(): void;
  };
  readonly EmbeddingCompositionState: new (capacity: number) => {
    apply(operation: string, input: string): string;
    free?(): void;
  };
  readonly EmbeddingBatchPlanner: new (maxItems: number, maxTokens: number, maxBytes: number) => EmbeddingBatchPlanner;
  readonly EmbeddingProviderClaims: new () => {
    claim(embedding: boolean, index: number, packet: Uint16Array): Uint32Array | null | undefined;
    hasDefault(provider: Uint16Array): boolean;
    free?(): void;
  };
  readonly EmbeddingActivation: new () => EmbeddingActivation;
  readonly EmbeddingHandleCache: new (capacity: number) => EmbeddingHandleCache;
  readonly EmbeddingTopology: new (words: Uint32Array) => EmbeddingTopology;
  readonly EmbeddingLimiter: new () => EmbeddingLimiter;
  embeddingRequestCapabilities(requested: number | undefined, read: (fact: number) => boolean): number;
  embeddingPositiveInteger(value: number): boolean;
  embeddingTokenLimit(limit: number): boolean;
  embeddingCacheKey(fields: Uint16Array): string | null | undefined;
  embeddingSpaceMatches?(actual: Uint16Array, expected: Uint16Array): boolean;
  embeddingSpaceMatchesText?(actual: string, expected: string): boolean;
  embeddingCacheExtent(length: number, dimensions?: number): boolean;
  embeddingValidPurpose(purpose: string): boolean;
  embeddingProviderOperation(kind: string): number;
  embeddingInputFault(values: Uint8Array): string;
  embeddingVectorIndexes(expected: Float64Array, actual: Float64Array): boolean;
  embeddingInvalidValue(values: Float64Array): number | null | undefined;
  embeddingWidthMismatch(widths: Float64Array, expected: number): number | null | undefined;
  embeddingVectorPolicy(): Uint8Array;
  embeddingVectorNumberMatches(value: number, expected?: number): boolean;
}
