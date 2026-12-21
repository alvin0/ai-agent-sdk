// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

export type RustErrorCallback = (payload: unknown, signal: AbortSignal, resolve: (value: unknown) => unknown) => unknown | Promise<unknown>

export interface RunRustTaskOptions {
  signal?: AbortSignal;
  /** Allow an aborted provider task to run its accounting and observation effects. */
  settleAfterAbort?: boolean;
  providerFailure?: (error: unknown) => {
    code: string;
    status?: number;
  };
  consumerReturnReason?: unknown;
  rehydrateError?: (error: unknown, resolveHandle: (value: unknown) => unknown) => unknown;
  errorDetails?: (error: unknown) => object;
  rehydrateUnhandledError?: (error: unknown) => unknown;
  decodeResult?: (value: unknown, resolveHandle: (value: unknown) => unknown) => unknown;
  opaqueErrors?: boolean;
  /** A callback that consumes its exception can keep it outside the task-wide error registry. */
  captureCallbackError?: (callback: string, error: unknown) => boolean;
  /** Internal callbacks that consume Rust error handles while the registry is alive. */
  errorCallbacks?: ReadonlyMap<string, RustErrorCallback>;
  describeCallbackError?: (callback: string, error: unknown) => Record<string, unknown> | undefined;
  rehydrateEmbeddingError?: (error: unknown) => unknown;
  onEmitOne?: (value: unknown, acknowledge: (id: number) => void, id: number) => void;
  onEmitMany?: (values: unknown[], acknowledge: (id: number) => void, id: number) => void;
  onEmit?: (value: unknown, signal: AbortSignal) => unknown | Promise<unknown>;
}
