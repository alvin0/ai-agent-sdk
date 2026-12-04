import type { ManagedTeamBindings, TeamResultClaims } from './managed-team.ts'
import type { EmbeddingProfileBindings } from './embedding-profile.ts'
import type { EmbeddingUsageBindings } from './embedding-usage.ts'
import type { HistoryBindings } from './history.ts'
import type { ModelPolicyBindings } from './model-policy.ts'
import type { DeliveryCheckpointBindings } from './delivery-checkpoint.ts'
import type { AgentConfigBindings } from './agent-config.ts'
import type { AgentDefinitionBindings } from './agent-definition.ts'
import type { SessionBindings } from './session.ts'
import type { TextPolicyBindings } from './text-policy.ts'

export type { TeamResultClaims } from './managed-team.ts'
export type { SessionInputAdmission } from './session.ts'
export type { HistoryIndex } from './history.ts'

export interface TraceIndex {
  open(id: Uint16Array, parent: Uint16Array): number
  latest(id: Uint16Array): number
  openText?(id: string, parent: string | null): number
  latestText?(id: string): number
  free?(): void
}

export interface TurnDriver {
  advance(feedback: number): number
  free?(): void
}

export interface StreamAdmission {
  accept(serializedBytes: number, kind: number, index: number): number
  check(serializedBytes: number): number
  checkWindow(events: number, serializedBytes: number): number
  observe(kind: number, index?: number): number
  free?(): void
}

export interface BlockCloseLedger {
  commit(slot: number, hasBlock: boolean): number
}

export interface ToolAdmission {
  reserve(exempt: boolean): boolean
  settle(exempt: boolean, confirmed: boolean): void
  readonly budgeted: number
  free?(): void
}

export interface CompactionState {
  consumePressureCooldown(): boolean
  beginPressure(): void
  setPressureBackoff(steps: number): void
  finishPressure(estimated: number, threshold: number): void
  failPressure(): void
  isOverflowTurn(turn: number): boolean
  resetOverflowTurn(turn: number): void
  allowOverflow(limit: number): boolean
  completeOverflow(): void
}

export interface MemoryCapacity {
  nextId(): number
  check(existingChars: number, chars: number, restoring: boolean): number
  commit(existing: boolean, resultingChars: number, id: string): number
  commitGenerated(existing: boolean, resultingChars: number, generatedId: number): number
  restore(existingChars: number, chars: number, id: string): number
  forget(chars: number): void
  free?(): void
}

export interface MailboxBudget {
  reserve(bytes: number): number
  release(bytes: number): void
  accept(bytes: number): void
  clear(): void
  free?(): void
}

export interface WaitGraph {
  wouldCycle(sender: Uint16Array, target: Uint16Array): boolean
  hold(sender: Uint16Array, target: Uint16Array): void
  release(sender: Uint16Array, target: Uint16Array): void
  clear(): void
  free?(): void
}

export interface FailoverRoutes {
  order(now: number): Uint32Array
  generation(index: number): number
  succeed(index: number, generation: number): void
  trip(index: number, now: number, ms: number): number
  free?(): void
}

export interface ModelAttemptSequence {
  reserve(): number
  usageTarget(openAttempts: number, soleOpenNumber: number): number
  free?(): void
}

export interface EmbeddingBatchCredit {
  readonly items: number
  readonly tokens: number
  readonly bytes: number
}

export interface EmbeddingBatchPlanner {
  offer(tokens: number, bytes: number): boolean
  totals(closed: boolean): Float64Array
  offerWithCredit?(credit: EmbeddingBatchCredit, nextTokens: number, nextBytes: number): Float64Array
  finishCredit?(credit: EmbeddingBatchCredit): Float64Array
  free?(): void
}

export interface EmbeddingLimiter {
  step(phase: number, observed: boolean): boolean
  dispatch(aborted: boolean): number
  finish(): number
  readonly started: number
  free?(): void
}

export interface RuntimeLifecycle {
  status(): number
  startClose(): void
  completeQuiescence(): void
  finishClose(): number
  quiescenceDecision(callerAborted: boolean, allSettled: boolean): number
  free?(): void
}

export interface RuntimeLeaseState {
  isOpen(): boolean
  isSettled(): boolean
  seal(): boolean
  settle(): boolean
  completeIfOpen(): boolean
  free?(): void
}

export interface SkillCatalogAdmission {
  preflight(id: number, allowed: boolean, candidate: boolean): number
  commit(id: number, bytes: number, candidate: boolean): number
  readonly strict: boolean
  free?(): void
}

export interface CatalogCache {
  reuse(now: number, force: boolean): number
  beginSuccess(now: number): number
  commitSuccess(permanent: boolean, expires: number): void
  beginFailure(now: number): number
  canServeStale(now: number): boolean
  nextRevision(): number
  free?(): void
}

export interface DeliveryQueueBudget {
  batchFits(bytes: number, envelope: number): boolean
  admission(bytes: number, hasVerbose: boolean, hasNormal: boolean): number
  add(bytes: number): void
  recordRetained(bytes: number): void
  remove(bytes: number, wasProtected: boolean): void
  protect(bytes: number): void
  unprotect(bytes: number): void
  readonly queuedBytes: number
  hasBatchBacklog(): boolean
  hasNoBacklog(): boolean
  underPressure(fraction: number): boolean
  free?(): void
}

export interface OutputSchemaValidator {
  visitLimit(): number
  observe(facts: Float64Array, visits: number): void
  verdict(): number
  free?(): void
}

export interface EvidenceSelection {
  acceptLine(line: number): boolean
  selected(): Uint32Array
  covers(required: Uint32Array): boolean
  free?(): void
}

export interface TeamSynthesisGuard {
  readonly exhausted: boolean
  readonly used: number
  observe(revision: number, outstanding: number): void
  wake(): void
  free?(): void
}

export interface RegistryTopology {
  get(route: number): number
  set(route: number, registration: number): number
  remove(route: number, expected: number): number
  ordered(): Uint32Array
}

export interface TeamWakeState {
  request(sequence: number, hasTask: boolean): boolean
  requested(): number
  pending(): boolean
  consume(through: number): void
  cancelRemaining(alreadyReported: boolean): boolean
  confirmIdle(observed: number): boolean
}

export interface TeamProgressRetry {
  failed(): boolean
  delivered(): void
}

export interface RustRuntime extends AgentConfigBindings, AgentDefinitionBindings, DeliveryCheckpointBindings,
  EmbeddingProfileBindings, EmbeddingUsageBindings, HistoryBindings, ManagedTeamBindings, ModelPolicyBindings,
  SessionBindings, TextPolicyBindings {
  readonly TeamWakeState: new () => TeamWakeState
  teamProgressDecision(phase: number, read: (fact: number) => boolean): number
  teamProgressReportAction(busy: boolean, elapsed: number, stallThreshold: number): number
  teamProgressStopBlocks(reason: string): boolean
  readonly TeamResultClaims: new () => TeamResultClaims
  readonly TeamProgressRetry: new (limit: number) => TeamProgressRetry
  teamProgressDelay(interval: number, elapsed: number, maxDuration: number): number
  managedSettlementBudget(messageByteLimit: number, reports: number): number
  readonly RegistryTopology: new () => RegistryTopology
  selectRegistryModel(words: Uint32Array, explicitRoute: number, explicitId: boolean): number
  skillActivationTransition(loaded: boolean, revisionMatches: boolean): number
  skillRestoreDecision(available: boolean, ownerMatches: boolean, resourceMatches: boolean): number
  skillLocatorRevisionsEqual(words: Float64Array, split: number): boolean
  readonly TraceIndex: new () => TraceIndex
  observationKeyFlags(key: string): number
  readonly AssistantToolIdIndex: new () => AssistantToolIdIndex
  contextSectionDecision(read: (fact: number) => number, maxTextBytes: number): number
  contextSectionNeedsResync(adopted: boolean, sameGeneration: boolean): boolean
  readonly TeamSynthesisGuard: new (revision: number, limit: number) => TeamSynthesisGuard
  runModelUsagePlan(policy: string, incomplete: boolean, cumulativeBudget: boolean): number
  runDeliveryPlan(reached: number, operational: boolean, rejected: number, pending: number): number
  runTerminalDelivery(accepted: boolean, durable: boolean, audit: boolean): number
  readonly OutputSchemaValidator: new () => OutputSchemaValidator
  readonly EvidenceSelection: new (lineCount: number) => EvidenceSelection
  evidenceDiagnosticLines(classification: Uint8Array): Uint32Array
  readonly DeliveryQueueBudget: new (
    maxEvents: number, maxBytes: number, maxBatchEvents: number, maxBatchBytes: number
  ) => DeliveryQueueBudget
  readonly CatalogCache: new (
    freshTtlMs: number, staleTtlMs: number, failureRetryMs: number, maxFailureRetryMs: number
  ) => CatalogCache
  readonly TurnDriver: new () => TurnDriver
  readonly StreamAdmission: new (maxEvents: number, maxBytes: number) => StreamAdmission
  readonly BlockCloseLedger: new () => BlockCloseLedger
  readonly ToolAdmission: new (limit: number) => ToolAdmission
  readonly CompactionState: new () => CompactionState
  readonly MemoryCapacity: new (maxItems: number, maxItemChars: number, maxStoredChars: number) => MemoryCapacity
  readonly MailboxBudget: new (maxMessages: number, maxBytes: number, evictOldest: boolean) => MailboxBudget
  readonly WaitGraph: new () => WaitGraph
  readonly FailoverRoutes: new (count: number) => FailoverRoutes
  readonly ModelAttemptSequence: new () => ModelAttemptSequence
  readonly EmbeddingBatchPlanner: new (maxItems: number, maxTokens: number, maxBytes: number) => EmbeddingBatchPlanner
  readonly EmbeddingLimiter: new () => EmbeddingLimiter
  readonly RuntimeLifecycle: new () => RuntimeLifecycle
  readonly RuntimeLeaseState: new () => RuntimeLeaseState
  readonly SkillCatalogAdmission: new (maxSkills: number, maxBytes: number, strict: boolean) => SkillCatalogAdmission
  toolScheduleAction(mode: number, started: number, remaining: number, limit: number): number
  toolReminderCursor(values: Float64Array, hardLimit: boolean): number
  tokenReminderCursor(limit: number, used: number, sent: number): number
  stepReminderDue(workSteps: number, remaining: () => number): boolean
  deliveryBatchPrefix(sizes: Float64Array, emptyBytes: number, maxBytes: number): number
  deliveryRetryDelay(failures: number, minMs: number, maxMs: number): number
  deliverySchedulerPolicies(): Uint8Array
  standaloneDeliveryBatchPrefix(sizes: Float64Array, initialBytes: number, maxBytes: number): Float64Array
  compactablePrefixLength(estimates: Float64Array, toolBlocks: Uint32Array, retainTokens: number): number
  compactablePrefixLengthText?(estimates: Float64Array, toolBlocks: string, retainTokens: number): number
  resolveCompactionBudget(present: number, operands: Float64Array): Float64Array
  worthCompacting(saved: number, cost: number, turns: number, tokenCost: number): boolean
  preToolPolicy(kind: string): number
  approvalPolicy(answer: string): number
  postToolPolicy(kind: string): number
  finalRoundDisposition(flags: number): number
  roundDecision(flags: number): number
  toolRoundStop(flags: number): number
  turnExhaustion(flags: number): number
  turnStepsAvailable(reasonAllowsWork: boolean, workSteps: number, limit: number, aborted: boolean): boolean
  validateUsageCounters(counters: Float64Array, normalize: boolean): Float64Array
  addUsageCounterSets(counters: Float64Array): Float64Array
  addUsageCounterSetsPacked?(units: string): Float64Array
  sumBudgetBuckets(counters: Float64Array): number
  foldUsageBudget(current: number, attempts: number, logical: number): number
  projectStreamBlocks(kinds: Uint8Array, projection: number): Uint8Array
  roundCommentaryEnd(length: number, boundary: number, policy: number): number
  toolArgumentFingerprint(units: Uint16Array): string
  toolArgumentFingerprintText?(value: string): string
  projectToolRepeats(keys: Uint32Array, previousCount: number): Float64Array
  planToolRepeatLimit?(keys: Uint32Array, previousCount: number, limit: number): Uint8Array
  outputSchemaSupportedFacts(facts: Float64Array): boolean
  validateCapturedOutputSchema(schema: Float64Array, value: Float64Array): number
  allocateHistoryImageOverflow(retained: number, added: number, keepLatest: number): Float64Array
  imageRetentionWindow(imageCount: number, limit: number, keepLatest: boolean): number
  summarizeImageRetention(deltas: Float64Array, receiptStart: number, receiptEnd: number): Float64Array
  repeatedToolSuffixCycle(steps: Uint32Array, maxPeriod: number): Uint32Array
  taskEdit(action: number, status: number, facts: number): number
  checkTaskGraph(offsets: Uint32Array, blockers: Uint32Array): number
  retryAttemptOpening(kind: number, capEnabled: boolean, buffered: boolean): number
  readonly RetryReasoningPrefix: new (cap: number) => {
    hold(read: (fact: number) => number): boolean
    holdDelta?(): boolean
    free?(): void
  }
  retryAdmission(flags: number, retries: number, maxRetries: number): number
  retryDelayPlan(always: boolean, requested: number, maxDelay: number): number
  retryBackoffDelay(values: Float64Array): number
  estimateContextCost(program: Float64Array): Float64Array
  estimateContextCostPacked?(program: string, float64Words: boolean): Float64Array
  estimateContextCostPackedHeader?(body: string, systemLength: number, messages: number, schemas: number): Float64Array
  estimateContextCostPackedSparse?(body: string, systemLength: number, messages: number, schemas: number): Float64Array
  planCompactionPrune(maxChars: number, lengths: Uint32Array): Float64Array
  planMemoryRender(remainingChars: number, rows: Float64Array, escapedLength: (index: number) => number): Float64Array
  compactionPressureBackoff(threshold: number, before: number, after: number, nonCompactable: number): number
  planCompactionReplay(maxChars: number, remaining: number, leaves: Float64Array): Float64Array
  toolTextWindow(units: Uint16Array, maxTokens: number): Uint32Array
  toolTextWindowText?(value: string, maxTokens: number): Uint32Array
  normalizeWriteScope(scope: Uint16Array): Uint16Array
  conflictingWriteScopes(left: Uint32Array, right: Uint32Array): Uint32Array
  managedWorkerState(status: number): number
  mergeUsageCounterRows(rows: Float64Array): Float64Array
  usageCoverageDecisions(): Uint8Array
  usageCoverageRollup(rows: Float64Array): Float64Array
  operationStatusRollup(rows: Uint8Array): Float64Array
  terminalAttemptCoverage(notSent: boolean, completeAndFinal: boolean, hasCounters: boolean): number
  supplementedAttemptCoverage(previous: number, invalid: boolean, hasCounters: boolean): number
  finalizeWindowReason(kind: number, forced: boolean, workStep: number, maxSteps: number): boolean
  finalizeWindowFits(spent: number, reserve: number, maxTokens: number): boolean
  finalizedAnswerAction(flags: number): number
  terminalAnswerAction(phase: number, flags: number, workSteps: number, maxSteps: number): number
  deepModeDecision(read: (fact: number) => number, limit: number): number
  agentModeCompletionGate(basic: boolean, read: (fact: number) => number): boolean
  agentModeSubmissionGate(read: (fact: number) => number): boolean
  agentModeProgressGate(candidate: boolean, read: (fact: number) => number): number
  agentAnswerHold(prefix: boolean, leadingMarker: boolean): boolean
  agentAnswerDirective(phase: number, read: (fact: number) => number): number
  embeddingRequestCapabilities(requested: number | undefined, read: (fact: number) => boolean): number
  embeddingTokenLimit(limit: number): boolean
  embeddingVectorPolicy(): Uint8Array
  embeddingVectorNumberMatches(value: number, expected?: number): boolean
  embeddingTokenViolations(estimates: Float64Array, limit: number): Uint32Array
  failoverClassification(code: string): number
}

interface AssistantToolIdIndex {
  record(id: Uint16Array, position: number): void
  hasAt(id: Uint16Array, position: number): boolean
  recordText?(id: string, position: number): void
  hasTextAt?(id: string, position: number): boolean
  free?(): void
}

type RustBackend = 'native' | 'wasm'
type NativeContextEncoder = (bytes: ArrayBufferLike) => string | undefined
let current: {
  readonly backend: RustBackend
  readonly binding: RustRuntime
  readonly canFinalizeWasm: boolean
  readonly encodeNativeContext?: NativeContextEncoder
} | undefined

export function getRustRuntime(): RustRuntime | undefined {
  return current?.binding
}

export function getPersistentRustRuntime(): RustRuntime | undefined {
  if (current?.backend === 'wasm'
    && (!current.canFinalizeWasm || typeof FinalizationRegistry !== 'function')) return undefined
  return current?.binding
}

export function rustRuntimeBackend(): RustBackend | undefined {
  return current?.backend
}

export function encodeNativeContextUtf16(bytes: ArrayBufferLike): string | undefined {
  return current?.encodeNativeContext?.(bytes)
}

export function installRustRuntime(
  backend: RustBackend, binding: RustRuntime, canFinalizeWasm = typeof FinalizationRegistry === 'function',
  encodeNativeContext?: NativeContextEncoder,
): void {
  if (current?.backend === 'native') return
  current = { backend, binding, canFinalizeWasm, ...(encodeNativeContext === undefined ? {} : { encodeNativeContext }) }
}
