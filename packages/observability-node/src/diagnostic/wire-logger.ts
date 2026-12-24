import { requireRuntime } from '../internal/rust-runtime.ts'
import { randomBytes } from 'node:crypto'
import { join, resolve } from 'node:path'
import type { JsonValue, ObservationContentPolicy } from '@alvin0/ai-agent-sdk-core/observability'
import { ensureSafeRoot, openExclusiveFile } from '../common/safe-filesystem.ts'

// BEGIN @generated public types

export interface ProviderWireLogRecord {
  readonly schemaVersion: 1;
  readonly type: string;
  readonly provider: string;
  readonly timestamp: string;
  readonly [key: string]: JsonValue;
}

export interface ProviderWireLogger {
  (record: ProviderWireLogRecord): Promise<void>;
  shutdown(): Promise<void>;
}

export interface DiagnosticWireLoggerOptions {
  readonly rootDir: string;
  readonly content: ObservationContentPolicy;
  readonly allowWireBodies: boolean;
  readonly now?: () => Date;
}
// END @generated public types

const hooks = { requireRuntime, resolve, join, ensureSafeRoot, openExclusiveFile, randomBytes }

/** Create an exact-wire logger only after two explicit high-risk opt-ins. */
export function createDiagnosticWireLogger(options: DiagnosticWireLoggerOptions): ProviderWireLogger {
  return requireRuntime().glue('nodeObservation', ['wireLogger', [options]], hooks) as ProviderWireLogger
}
