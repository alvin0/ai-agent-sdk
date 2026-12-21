import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { runtimePackage } from './common.mts'

const sharedExports = `
  AssistantToolIdIndex BlockCloseLedger CatalogCache CompactionState CompositionAttempt CompositionQueue
  DeliveryQueueBudget EvidenceSelection FailoverRoutes LeafAssembler LeafObservationQueue LoopEventQueue
  LoopProgram MailboxBudget MemoryCapacity ModelAttemptSequence OutputSchemaValidator RegistryTopology
  RetryReasoningPrefix RuntimeLeaseState RuntimeLifecycle SkillCatalogAdmission StreamAdmission
  TeamProgressRetry TeamReceiptState TeamSurface TeamSynthesisGuard TeamWakeState ToolAdmission TraceIndex
  TurnDriver UsageEventBuffer WaitGraph addUsageCounterSets agentAnswerDirective agentAnswerHold
  agentModeCompletionGate agentModeProgressGate agentModeSubmissionGate agentStreamHeader
  allocateHistoryImageOverflow approvalPolicy checkTaskGraph compactablePrefixLength
  compactionPressureBackoff compositionTask conflictingWriteScopes contextSectionDecision
  contextSectionNeedsResync deepModeDecision deliveryBatchPrefix deliveryRetryDelay
  deliverySchedulerPolicies estimateContextCost evidenceDiagnosticLines failoverClassification
  finalRoundDisposition finalizeWindowFits finalizeWindowReason finalizedAnswerAction foldUsageBudget
  imageRetentionWindow jsonGraph leafPolicy managedSettlementBudget managedWorkerState mergeUsageCounterRows
  normalizeWriteScope observationKeyFlags operationStatusRollup outputSchemaSupportedFacts
  planCompactionPrune planCompactionReplay planMemoryRender planToolRepeatLimit postToolPolicy preToolPolicy
  projectStreamBlocks projectToolRepeats projectUsageBudget repeatedToolSuffixCycle resolveCompactionBudget
  retryAdmission retryAttemptOpening retryBackoffDelay retryDelayPlan rollupUsageBudget roundCommentaryEnd
  roundDecision runDeliveryPlan runModelUsagePlan runTerminalDelivery selectRegistryModel
  skillActivationTransition skillLocatorRevisionsEqual skillRestoreDecision standaloneDeliveryBatchPrefix
  stepReminderDue sumBudgetBuckets summarizeImageRetention supplementedAttemptCoverage taskEdit
  teamProgressDecision teamProgressDelay teamProgressReportAction teamProgressStopBlocks
  terminalAnswerAction terminalAttemptCoverage tokenReminderCursor toolArgumentFingerprint toolArgumentPlan
  toolEstimateTokens toolJsonErrorOffset toolOutputSchemaSupported toolReminderCursor toolRoundStop
  randomDraw historyAdmission registryAdmission admitPrograms admitTool toolScheduleAction toolSchemaFacts toolSpillCharacters toolSpillWindow toolTextWindow turnExhaustion
  turnStepsAvailable usageCoverageDecisions usageCoverageRollup usageEstimation validateCapturedOutputSchema
  validateUsageCounters worthCompacting
`.trim().split(/\s+/)

const handleTypes = `
  TraceIndex TurnDriver StreamAdmission BlockCloseLedger ToolAdmission CompactionState MemoryCapacity
  MailboxBudget WaitGraph FailoverRoutes ModelAttemptSequence RuntimeLifecycle RuntimeLeaseState
  SkillCatalogAdmission CatalogCache DeliveryQueueBudget OutputSchemaValidator EvidenceSelection
  TeamSynthesisGuard RegistryTopology TeamWakeState TeamProgressRetry RunLedgerLifecycle
`.trim().split(/\s+/)

const manualGroups = [
  ['embedding-policy', 'EmbeddingPolicyBindings'],
  ['managed-team', 'ManagedTeamBindings'],
  ['embedding-profile', 'EmbeddingProfileBindings'],
  ['embedding-usage', 'EmbeddingUsageBindings'],
  ['history', 'HistoryBindings'],
  ['model-policy', 'ModelPolicyBindings'],
  ['delivery-checkpoint', 'DeliveryCheckpointBindings'],
  ['agent-config', 'AgentConfigBindings'],
  ['agent-definition', 'AgentDefinitionBindings'],
  ['session', 'SessionBindings'],
  ['text-policy', 'TextPolicyBindings'],
  ['task', 'RustTaskBindings'],
]

function renderWasmBindings(source) {
  // The remaining wasm-bindgen declarations are its WASM initialization API.
  const end = source.indexOf('export type InitInput')
  if (end < 0) throw new Error('Core WASM declarations have no initialization boundary')
  const names = new Set([...sharedExports, 'RustTask', 'RunLedgerLifecycle', 'mcpDispatch', 'mcpToolFrame', 'mcpToolProject'])
  const declarations = source.slice(0, end).trim().split(/\n\n+/).filter(block => {
    const name = /(?:^|\n)export (?:class|function) (\w+)/.exec(block)?.[1]
    return name !== undefined && names.delete(name)
  })
  if (names.size !== 0) throw new Error(`Missing Core WASM declarations: ${[...names].join(', ')}`)
  return declarations.join('\n\n')
}

function renderCommonContract() {
  const imports = manualGroups.map(([path, name]) => `import type { ${name} } from './${path}.js'`)
  const manual = manualGroups.map(([, name]) => name).join(' &\n  ')
  const keys = sharedExports.map(name => JSON.stringify(name)).join(' |\n  ')
  const exported = handleTypes.map(name => `export type ${name} = InstanceType<RustRuntime['${name}']>`)
  return `
${imports.join('\n')}
import type { RustSyncDispatch, RustTask } from './task.js'
import type { TeamBoardBinding } from '../rust-host/team-board.js'

type Manual = ${manual}
type ExportName = ${keys}
type SharedArgs<A extends readonly unknown[]> = { [K in keyof A]: Exclude<A[K], number[] | null> }
type ResultOf<R> = R extends Wasm.RustTask ? RustTask : R
type Method<F> = F extends (...args: infer A) => infer R ? (...args: SharedArgs<A>) => ResultOf<R> : F
type OptionalHandleKeys = 'free' | 'state' | 'restoreState'
type SharedHandle<H> = {
  [K in keyof H as K extends symbol | OptionalHandleKeys ? never : K]: Method<H[K]>
} & {
  [K in Extract<keyof H, OptionalHandleKeys>]?: Method<H[K]>
}
type NativeHandleExtensions = {
  AssistantToolIdIndex: {
    recordText?(id: string, position: number): void
    hasTextAt?(id: string, position: number): boolean
  }
  RetryReasoningPrefix: { holdDelta?(): boolean }
}
type Extension<K> = K extends keyof NativeHandleExtensions ? NativeHandleExtensions[K] : unknown
type Shared<K, F> = F extends new (...args: infer A) => infer H
  ? new (...args: SharedArgs<A>) => SharedHandle<H> & Extension<K> : Method<F>
type Ledger = Omit<SharedHandle<Wasm.RunLedgerLifecycle>, 'operationStatus'> & {
  operationStatus(index: number): string | null | undefined
}
type Policy = (operation: string, input: string, effect: (kind: string, payload: string) => string) => string
type Task = (operation: string, input: string, sync?: RustSyncDispatch) => RustTask

export type RustRuntime = Manual & {
  readonly [K in Exclude<ExportName, keyof Manual>]: Shared<K, (typeof Wasm)[K]>
} & {
  coreJsGlue(method: string, args: readonly unknown[]): unknown
  readonly RunLedgerLifecycle: new () => Ledger
  readonly TeamBoardState: new () => TeamBoardBinding
  agentPolicy: Policy
  compositionPolicy: Policy
  memoryConfigPolicy: Policy
  skillPolicy: Policy
  mcpDispatch?: typeof Wasm.mcpDispatch
  mcpToolFrame: typeof Wasm.mcpToolFrame
  mcpToolProject: typeof Wasm.mcpToolProject
  mcpTask?: Task
  nodeTask?: Task
  nodePolicy?(operation: string, input: string, effect: RustSyncDispatch): string
  compactablePrefixLengthText?(estimates: Float64Array, toolBlocks: string, retainTokens: number): number
  addUsageCounterSetsPacked?(units: string): Float64Array
  toolArgumentFingerprintText?(value: string): string
  estimateContextCostPacked?(program: string, float64Words: boolean): Float64Array
  estimateContextCostPackedHeader?(body: string, systemLength: number, messages: number, schemas: number): Float64Array
  estimateContextCostPackedSparse?(body: string, systemLength: number, messages: number, schemas: number): Float64Array
  toolTextWindowText?(value: string, maxTokens: number): Uint32Array
}

${exported.join('\n')}
`
}

const { root, wasmStage } = runtimePackage('core')
const source = readFileSync(resolve(wasmStage, 'sdk.d.ts'), 'utf8')
const wasm = renderWasmBindings(source)
const output = `// @generated from Core wasm-bindgen declarations by scripts/rust-build/core-types.mjs
declare namespace Wasm {
${wasm.split('\n').map(line => line.length === 0 ? line : '  ' + line).join('\n')}
}
${renderCommonContract()}`
writeFileSync(resolve(root, 'src/internal/rust-runtime/core-bindings.generated.d.ts'), output)
