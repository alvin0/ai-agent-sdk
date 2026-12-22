import { observationScope, type ProviderScope } from "./run-observation-effects.ts"
import { waitForHost } from "./run-host-wait.ts"
import { performWire } from "./host-executor.ts"
import { streamTeardown } from "./run-settlement.ts"
import { ModelError } from "../../errors/model-error.ts"
import { snapshotUnsettledModelCall } from "../../runtime/model-call-runtime.ts"
import { errorCodeOf, messageOf } from "../../errors/thrown-value.ts"
import { normalizeModelFailure } from "../../errors/failure.ts"

import type { ModelCapabilities } from "./run-capabilities.ts"
import type { ModelCallPolicyDecision } from "../../agent/accounting/contracts.ts"
import type { GenerateOptions } from "../../contract/index.ts"
import type { ModelCallReport, ModelInvocationContext } from "../../observation/report.ts"
import { modelIdentity, runSpanId, runTraceId } from "./run-entropy.ts"
import { transportRegistration, runEngineAdapter } from "./run-engine-registry.ts"
import { runAbortScope } from "./run-abort-scope.ts"
import { streamAdapter } from "../../runtime/model-stream.ts"
import { deepFreeze } from "../../primitives/freeze.ts"
import { requireRustRuntime } from "../rust-runtime/index.ts"
import {
  attachModel, disposeModel, runStamp, type ModelClosed, type ModelCompletion, type ModelTiming, type OpenStream,
} from "./run-model-io.ts"
export { runStamp, type ModelCompletion, type ModelClosed } from "./run-model-io.ts"

export type ModelOptions<D extends ModelCapabilities> = [
  invocationContext?: ModelInvocationContext,
  record?: (report: ModelCallReport, request: GenerateOptions) => Promise<ModelCallPolicyDecision>,
  direct?: D,
  firstModel?: ReturnType<typeof modelIdentity>,
]

type Interruption = Omit<import("./run-commands.ts").SessionAbort, "stamp" | "providerSequence" | "beforeModelDispatch">
export interface ModelPort {
  readonly openedModel: boolean
  interrupted(stamp: ReturnType<typeof runStamp>, timeout: number): Interruption | Promise<Interruption>
  dispatch(id: number, input: GenerateOptions, waitMs?: number, plan?: string): ModelCompletion | Promise<ModelCompletion>
  pull(id: number, waitMs?: number): Promise<ModelCompletion>
  reports: ModelCallReport[]
  invocationContextForProvider(): ModelInvocationContext | undefined
  beginObservationScope(scope: ProviderScope): void
  takeObservationReceipt(): { id: ProviderScope["lease"]["id"]; nextSequence: number } | undefined
  readonly report: ModelCallReport | undefined
  readonly accountingStop: "required" | "unavailable" | undefined
  readonly timing: ModelTiming | undefined
  closeForFailure(id: number, message: string, timeout: number): Promise<ModelClosed>
  close(): Promise<void>
}

// Preserve enumerable live getters without calling back into Rust for each read.
export const live = (get: () => unknown) => ({ get, enumerable: true, configurable: true })
export function modelPorts() {
  return { copy: (source: object) => ({ ...source }), ModelError, snapshotUnsettledModelCall, errorCodeOf, messageOf, normalizeModelFailure,
    performWire, waitForHost, streamTeardown, runStamp, modelIdentity, runSpanId, runTraceId,
    transportRegistration, runEngineAdapter, runAbortScope, streamAdapter, deepFreeze, requireRustRuntime, attachModel, disposeModel, observationScope,
    completion: (kind: string, id: number, chunks: unknown[], eof: boolean) => ({ kind, id, chunks, eof }),
    registryStream: (kind: string, handle: object, request: object, timing: object) => ({ kind, handle, request, timing }),
    returnStream: (active: OpenStream) => active.iterator.return?.(),
    deferReturn: (active: OpenStream) => Promise.resolve().then(() => active.iterator.return?.()),
  }
}
