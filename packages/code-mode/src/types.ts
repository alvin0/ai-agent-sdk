import type {
  ExperimentalNestedCallOptions,
  ExperimentalNestedLoadResult,
  ExperimentalNestedToolDescriptor,
  ExperimentalNestedToolResult,
} from '@alvin0/ai-agent-sdk-core/agent'
import type { JsonValue } from '@alvin0/ai-agent-sdk-core/tools'

/**
 * Limits every executor must enforce. Executor packages may add their own
 * (worker heap, reply size); these are the ones a host reasons about.
 */
export interface CodeModeLimits {
  /** Wall-clock allowance for one run, excluding time children spend waiting for a person. */
  readonly wallMs: number
  /** Guest CPU allowance. Time spent waiting for the host does not count. */
  readonly cpuMs: number
  /** Guest heap limit. Not a total process memory limit. */
  readonly memoryBytes: number
  /** Largest accepted source, in UTF-8 bytes. */
  readonly maxSourceBytes: number
  /** Maximum retained console payload in UTF-8 bytes. */
  readonly maxLogBytes: number
  /** Largest result the run may return, in UTF-8 bytes of its JSON form. */
  readonly maxResultBytes: number
}

export const DEFAULT_CODE_MODE_LIMITS: CodeModeLimits = Object.freeze({
  wallMs: 60_000,
  cpuMs: 5_000,
  memoryBytes: 16 * 1024 * 1024,
  maxSourceBytes: 32 * 1024,
  maxLogBytes: 16 * 1024,
  maxResultBytes: 16 * 1024,
})

/**
 * The only way out of the sandbox. Every call goes through the scheduler's
 * admission, policy, approval, checkpoint and interceptor stages.
 */
export interface CodeModeBridge {
  call(
    toolName: string, args: JsonValue, options?: ExperimentalNestedCallOptions,
  ): Promise<ExperimentalNestedToolResult>
  load(handle: string): ExperimentalNestedLoadResult
}

export interface CodeModeRequest {
  /** Source exactly as the model wrote it. */
  readonly code: string
  /** The granted tools, captured when the run started. */
  readonly catalog: readonly ExperimentalNestedToolDescriptor[]
  readonly limits: CodeModeLimits
  /** Host-supplied code run before the model's code, with no extra authority. */
  readonly prelude?: string
  readonly waits?: (listener: (waiting: boolean) => void) => () => void
  /** Aborted when the turn is cancelled. The executor must stop the guest. */
  readonly signal: AbortSignal
}

export interface CodeModeError {
  /** Stable machine-readable code, e.g. `PROGRAM_DEADLINE`. */
  readonly code: string
  /** Shown to the model. Never a stack trace. */
  readonly message: string
}

export interface CodeModeRunResult {
  readonly result?: JsonValue
  readonly error?: CodeModeError
  /** Console output captured from the guest, in order. */
  readonly logsDropped?: { readonly entries: number; readonly bytes: number }
  readonly logs: readonly string[]
}

/**
 * Runs model-written code in isolation. Implementations must fail closed:
 * when the sandbox is unavailable they return an error, never evaluate on
 * the host.
 */
export interface CodeModeExecutor {
  /** How guest code calls tools. Defaults to `await`. */
  readonly callStyle?: 'await' | 'direct'
  /** Short identifier for traces and diagnostics, e.g. `quickjs-async`. */
  readonly id: string
  execute(request: CodeModeRequest, bridge: CodeModeBridge): Promise<CodeModeRunResult>
  /** Releases pooled resources. Optional. */
  close?(): Promise<void>
}
