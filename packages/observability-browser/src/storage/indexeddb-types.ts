import type { ObservationEvent } from '@alvin0/ai-agent-sdk-core'
import type { USAGE_KEY } from './indexeddb-support.ts'

export const BROWSER_OBSERVATION_ERROR_CODES = Object.freeze({
  quota: 'OBSERVABILITY_BROWSER_QUOTA', unavailable: 'OBSERVABILITY_EXPORT_FAILED',
} as const)

// BEGIN @generated public types

export type BrowserObservationErrorCode =
  typeof BROWSER_OBSERVATION_ERROR_CODES[keyof typeof BROWSER_OBSERVATION_ERROR_CODES]
// END @generated public types

export class BrowserObservationError extends Error {
  override readonly name = 'BrowserObservationError'
  readonly code: BrowserObservationErrorCode
  constructor(code: BrowserObservationErrorCode, message: string, options?: ErrorOptions) {
    super(message, options)
    this.code = code
  }
}

// BEGIN @generated public types

export interface IndexedDbObservationExporterOptions {
  readonly id?: string;
  readonly databaseName?: string;
  readonly indexedDB?: IDBFactory;
  readonly maxEvents?: number;
  readonly maxBytes?: number;
  readonly openTimeoutMs?: number;
}

export interface BrowserQueueStats {
  readonly eventCount: number;
  readonly totalBytes: number;
  readonly batchCount: number;
}

export interface UsageRecord {
  readonly key: typeof USAGE_KEY;
  eventCount: number;
  totalBytes: number;
  nextOrder: number;
}

export interface EventRecord {
  readonly itemKind: 'event' | 'run-record';
  readonly runId: string;
  readonly sequence: number;
  readonly eventId: string;
  readonly priority: ObservationEvent['priority'];
  readonly order: number;
  readonly bytes: number;
  readonly payloadJson: string;
  batchId?: string;
}

export interface BatchRecord {
  readonly batchId: string;
  readonly createdAt: string;
  readonly eventIds: readonly string[];
  readonly order: number;
}

export interface ItemIdentity {
  readonly itemKind: EventRecord['itemKind'];
  readonly runId: string;
  readonly sequence: number;
  readonly id: string;
  readonly priority: ObservationEvent['priority'];
}
// END @generated public types

