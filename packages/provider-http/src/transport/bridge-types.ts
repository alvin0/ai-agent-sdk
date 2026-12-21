// @generated from rust/core/src/public_types by scripts/generate-public-types.mjs

import type { ModelAdapter } from '@alvin0/ai-agent-sdk-core'
import type { ResolvedTransportLimits } from './limits.ts'
import type { HttpTransportRequestInput, PreparedWireBody } from './session-types.ts'

export type Callback = (payload: unknown, signal: AbortSignal) => unknown

interface RustHostOptions {
  readonly fetch: typeof fetch;
  readonly preparedBody?: object;
  readonly takeBody?: (response: Response) => boolean;
  readonly callbacks: ReadonlyMap<string, Callback>;
  readonly responseHeaders?: (response: Response) => [string, string][];
}

interface RunRustTaskOptions {
  readonly signal: AbortSignal;
  readonly settleAfterAbort: true;
  readonly consumerReturnReason: object;
  readonly providerFailure: (error: unknown) => {
    code: string;
    status?: number;
  };
  readonly rehydrateError: (error: unknown, resolveHandle: (value: unknown) => unknown) => unknown;
}

export interface Runtime {
  plainData: object;
  catalog(args: unknown[]): unknown;
  glue(method: string, args: unknown[], hooks: object): unknown;
  family: {
    policy<T>(operation: string, input: unknown, effects: Record<string, (input: any) => unknown>): T;
  };
  adapter(receiver: object, prototype: object, platform: object): {
    list: ModelAdapter['listModels'];
    resolve: ModelAdapter['resolveModel'];
    prepare: ModelAdapter['prepareCall'];
    stream: ModelAdapter['stream'];
  };
  operate(input: unknown, host: Pick<RustHostOptions, 'callbacks'>, options: OperationControls, stream?: boolean): unknown;
  stream(input: unknown, host: RustHostOptions, options: RunRustTaskOptions): AsyncIterable<unknown>;
  json(input: unknown, host: RustHostOptions, options: RunRustTaskOptions): Promise<unknown>;
}

type OperationControls = Partial<Pick<RunRustTaskOptions, 'signal' | 'rehydrateError'>> & {
  settleAfterAbort?: boolean;
}

type WireBody = Pick<PreparedWireBody, 'value' | 'encoded'>

export type OpenBridgeInput = Omit<HttpTransportRequestInput, 'body' | 'errorCode'> & {
  body: WireBody | ((signal: AbortSignal) => WireBody | Promise<WireBody>);
  errorCode?: (status: number, detail: string) => string | undefined;
  preparedBody?: object;
  loggedBody?: () => unknown;
  releaseSerializedBody?: () => void;
}

export interface BridgePipeline {
  raw?: true;
  json?: true;
  logResponse?: boolean;
  codec?: unknown;
  limits?: {
    maxEvents: number;
    maxEventChars: number;
    idleTimeoutMs?: number;
  };
}

export interface OpenBridge {
  host: RustHostOptions;
  plan: unknown;
  taskOptions: RunRustTaskOptions;
  limits: ResolvedTransportLimits;
  readonly response: Response | undefined;
  signal: AbortSignal;
  close(): Promise<void>;
}

export interface ResolvingBridge extends Pick<OpenBridge, 'host' | 'taskOptions' | 'close'> {
  plan: {
    setup: true;
  };
  displayName: string;
}

export type LogPayload = Record<string, unknown> & {
  timestampMs: number;
}
