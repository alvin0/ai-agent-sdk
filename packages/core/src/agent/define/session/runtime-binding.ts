import type { CallConfig } from '../../../contract/index.ts'
import type { CorrelationContext } from '../../../observation/index.ts'
import type { SdkLogger } from '../../../logging/types.ts'
import type { RuntimeMemoryPersistence } from '../../memory/persistence-types.ts'
import type { SpillStore } from '../../tool/output-budget/types.ts'
import type {
  ToolSourceRunReference, ToolSourceRunSnapshot,
} from '../../tool/source-types.ts'
import type { AgentSession } from '../session.ts'
import type { AgentInput, AgentInvocationOptions, AgentRunHandle } from './types.ts'
import type { CompactionResult } from '../../memory/compaction.ts'
import type { LegacyRunReport } from '../../accounting/report.ts'

export interface RuntimeSessionConfiguration
  extends Readonly<Pick<CallConfig, 'provider' | 'model' | 'reasoningEffort' | 'maxTokens'>> {
  readonly oneShot?: boolean
  readonly logger?: (correlation: CorrelationContext) => SdkLogger
  readonly prepareTools?: (
    signal: AbortSignal,
    logger: SdkLogger,
    occupiedNames: readonly string[],
  ) => ToolSourceRunSnapshot
  readonly memory?: RuntimeMemoryPersistence
  readonly memoryBindingId?: string
  readonly spillStore?: SpillStore
}

export type RuntimeSessionRunHandle = AgentRunHandle & {
  readonly traceId: string
  readonly toolSourceSnapshots: Promise<readonly ToolSourceRunReference[]>
  readonly eventsSettled: Promise<void>
  abort(reason?: unknown): void
  seal(): AgentRunHandle['report']
}

type RuntimeStream = (
  input: AgentInput,
  invocation: AgentInvocationOptions,
  additionalInstructions?: string,
) => AgentRunHandle

type RuntimePendingStream = (invocation: AgentInvocationOptions) => AgentRunHandle

export interface RuntimeCompactionOutcome {
  readonly result: CompactionResult | null
  readonly report: LegacyRunReport
  readonly failure?: unknown
}

type RuntimeCompact = (invocation: AgentInvocationOptions) => Promise<RuntimeCompactionOutcome>

const streams = new WeakMap<AgentSession, RuntimeStream>()
const pendingStreams = new WeakMap<AgentSession, RuntimePendingStream>()
const compactors = new WeakMap<AgentSession, RuntimeCompact>()
const configurations = new WeakMap<AgentSession, RuntimeSessionConfiguration>()
const configured = new WeakMap<AgentSession, () => void>()

export function attachRuntimeSession(
  session: AgentSession,
  stream: RuntimeStream,
  streamPending: RuntimePendingStream,
  bindings: { compact: RuntimeCompact; onConfigure: () => void },
): void {
  streams.set(session, stream)
  pendingStreams.set(session, streamPending)
  compactors.set(session, bindings.compact)
  configured.set(session, bindings.onConfigure)
}

export function streamPendingRuntimeSession(
  session: AgentSession,
  invocation: AgentInvocationOptions,
): RuntimeSessionRunHandle {
  const stream = pendingStreams.get(session)
  if (stream === undefined) throw new TypeError('Runtime session is unavailable')
  return stream(invocation) as RuntimeSessionRunHandle
}

export function compactRuntimeSession(
  session: AgentSession,
  invocation: AgentInvocationOptions,
): Promise<RuntimeCompactionOutcome> {
  const compact = compactors.get(session)
  if (compact === undefined) throw new TypeError('Runtime session is unavailable')
  return compact(invocation)
}

export function runtimeSessionConfiguration(
  session: AgentSession,
): RuntimeSessionConfiguration | undefined {
  return configurations.get(session)
}

/** Internal composition seam; keeps run-only overlays out of preserved legacy options. */
export function streamRuntimeSession(
  session: AgentSession,
  input: AgentInput,
  invocation: AgentInvocationOptions,
  additionalInstructions?: string,
): RuntimeSessionRunHandle {
  const stream = streams.get(session)
  if (stream === undefined) throw new TypeError('Runtime session is unavailable')
  return stream(input, invocation, additionalInstructions) as RuntimeSessionRunHandle
}

/** Preserve reasoning-effort omission while binding one high-level runtime session. */
export function configureRuntimeSessionModel(
  session: AgentSession,
  configuration: RuntimeSessionConfiguration,
): void {
  const onConfigure = configured.get(session)
  if (onConfigure === undefined) throw new TypeError('Runtime session is unavailable')
  const bindingId = configuration.memory?.bindingId
  configurations.set(session, Object.freeze({ ...configuration,
    ...(bindingId === undefined ? {} : { memoryBindingId: bindingId }) }))
  onConfigure()
}

/** Drop the execution bindings while retaining the metadata needed for snapshots. */
export function releaseRuntimeSessionBinding(session: AgentSession): void {
  const configuration = configurations.get(session)
  if (configuration === undefined) return
  const { provider, model, memoryBindingId } = configuration
  configurations.set(session, Object.freeze({ provider, model,
    ...(memoryBindingId === undefined ? {} : { memoryBindingId }) }))
}
