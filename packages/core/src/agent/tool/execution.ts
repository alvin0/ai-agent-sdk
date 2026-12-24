import { agentGlue } from '../mode/glue.ts'
import { isJsonValue, detachedFrozen,
// BEGIN @generated public types
  type JsonObject
// END @generated public types
} from '../../primitives/index.ts'
// BEGIN @generated public types
import type { ToolExecutionResult } from './definition.ts'
// END @generated public types
import { ToolError } from './errors.ts'
// BEGIN @generated public types
import type { ToolCallContext, ToolInterceptor } from './pipeline-contract.ts'
/** Claims describe what a backend actually enforces, not permissions granted by policy. */
export interface ToolExecutionCapabilities {
  readonly cancellation: 'cooperative' | 'forced';
  readonly filesystem: 'host' | 'restricted' | 'none';
  readonly network: 'host' | 'restricted' | 'none';
  readonly cleanup: 'best-effort' | 'guaranteed';
}

export interface ToolExecutionRequest {
  readonly operationId: string;
  readonly toolName: string;
  readonly args: unknown;
  /** Trusted host identity; never sourced from model arguments. */
  readonly identity: JsonObject;
  readonly signal: AbortSignal;
}

export interface ToolExecutionBackend {
  readonly id: string;
  readonly capabilities: ToolExecutionCapabilities;
  execute(request: ToolExecutionRequest, local: () => Promise<ToolExecutionResult>): Promise<ToolExecutionResult>;
}
// END @generated public types
export const localToolExecutionBackend: ToolExecutionBackend = Object.freeze({
  id: 'local',
  capabilities: Object.freeze({ cancellation: 'cooperative', filesystem: 'host', network: 'host',
    cleanup: 'best-effort' }),
  execute: (_request: ToolExecutionRequest, local: () => Promise<ToolExecutionResult>) => local(),
})

// BEGIN @generated public types
export interface ToolOperation {
  readonly operationId: string;
  readonly toolName: string;
  readonly args: unknown;
  readonly identity: JsonObject;
}

export type ToolOperationClaim = {
  readonly status: 'claimed';
} | {
  readonly status: 'completed';
  readonly operation: ToolOperation;
  readonly result: ToolExecutionResult;
} | {
  readonly status: 'unknown';
  readonly operation: ToolOperation;
}

/**
 * Separate from conversation memory. The host adapter must durably and atomically claim an ID.
 * An existing in-progress claim is unknown after restart, never implicitly retryable.
 * complete must persist before resolving. Reconciliation is host-owned.
 */
export interface ToolExecutionStore {
  claim(operation: ToolOperation, signal: AbortSignal): Promise<ToolOperationClaim>;
  complete(operation: ToolOperation, result: ToolExecutionResult, signal: AbortSignal): Promise<void>;
}
// END @generated public types

/** Attach via session.interceptors. Policy and approval still run before this adapter,
 * and post-policy still sanitizes both fresh and recovered results. No automatic retry. */
export function createToolExecutionInterceptor(options: {
  readonly backend?: ToolExecutionBackend; readonly identity: JsonObject
  /** Stable across recovery, scoped to tenant/session by the authenticated host. */
  readonly operationId: (call: ToolCallContext) => string; readonly store?: ToolExecutionStore
}): ToolInterceptor {
  return agentGlue('toolExecution', [options], { localToolExecutionBackend, detachedFrozen, isJsonValue, ToolError })
}