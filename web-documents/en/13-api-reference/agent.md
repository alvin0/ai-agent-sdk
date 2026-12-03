# `Agent`

Everything that creates, binds, or runs an agent. Import from
`@alvin0/ai-agent-sdk-core` (or `@alvin0/ai-agent-sdk-core/agent` for the authoring route).

## Factories

```ts
createAgentRuntime(options: AgentRuntimeOptions): Promise<AgentRuntime>
defineAgent(input: AgentDefinitionInput): DefinedAgent
cloneAgent(agent: DefinedAgent, overrides: CloneAgentOverrides): DefinedAgent
```

## `AgentRuntime`

```ts
interface AgentRuntime {
  providers(): readonly RuntimeProviderInfo[]
  modelCatalog(route: string, options?: ModelCatalogOptions): Promise<RuntimeModelCatalogSnapshot>
  agent(definition: RuntimeAgentBindingInput): RuntimeAgent
  team(options: RuntimeAgentTeamOptions): RuntimeAgentTeam
  logger(context?: { scope?: string; fields?: Readonly<JsonObject> }): SdkLogger
  diagnostics(): RuntimeDiagnosticSnapshot
  close(options?: { signal?: AbortSignal }): Promise<RuntimeCloseReport>
}
```

### `AgentRuntimeOptions`

| Option | Type | Notes |
| --- | --- | --- |
| `providers` | `readonly ComposableModelProviderPlugin[]` | **Required** |
| `defaultProvider` | `string` | Route used when an agent omits `model.provider` |
| `signal` | `AbortSignal` | Aborts startup |
| `resource` | `RuntimeObservationResourceInput` | `serviceName`, `serviceVersion`, `environment`, `attributes`. The runtime label (`node`/`edge`/`browser`) is **detected**, not passed. |
| `observability` | `RuntimeOwnerObservabilityOptions` | See [Observability](/en/13-api-reference/observability) |
| `closeTimeoutMs` | `number` | Quiescence deadline for `close()` |
| `startupTimeoutMs` | `number` | Deadline for provider `ready()` boundaries |
| `diagnosticMaxEvents` / `diagnosticMaxBytes` | `number` | Bound the diagnostic ring |

### `RuntimeCloseReport`

```ts
{
  state: 'closed'
  quiescenceEnd: 'settled' | 'timeout' | 'caller-abort'
  deadlineReached: boolean
  activeRunsAtClose: number
  abortedRuns: number
  unsettledRuns: number                                  // > 0 is a defect
  operations: readonly RuntimeOperationCloseSummary[]
  components: readonly RuntimeComponentCloseReport[]
  observationHealth: RuntimeObservationHealthSnapshot
}
```

## `RuntimeAgent`

```ts
interface RuntimeAgent {
  readonly model: ModelTarget
  generate(input: string, options?: RuntimeAgentInvocationOptions): Promise<RuntimeAgentResponse>
  stream(input: string, options?: RuntimeAgentInvocationOptions): RuntimeAgentRunHandle
  createSession(options?: RuntimeAgentSessionOptions): RuntimeAgentSession
  resumeSession(snapshot: RuntimeAgentSessionSnapshot, options?: RuntimeAgentSessionOptions): RuntimeAgentSession
}
```

### `RuntimeAgentDefinitionInput`

```ts
{
  id: string
  name?: string
  description?: string
  model: ModelTarget                 // { provider, id? }
  instructions: string
  effort?: string
  maxTokens?: number
  outputFormat?: ModelOutputFormat
  mode?: 'basic' | 'deep' | 'deep-human-in-loop'
  tools?: readonly ToolDefinition[]
  nativeTools?: readonly NativeToolSchema[]
  toolChoice?: ToolChoice
  toolSources?: readonly ToolSource[]
  skills?: readonly RuntimeSkillSource[]
  allowedSkillIds?: readonly string[]
  contextSections?: readonly ContextSection[]
  memory?: MemoryBinding
  compaction?: AgentCompactionOptions | false
  maxTurns?: number | 'auto'
  maxToolCalls?: number
  commentary?: 'auto' | 'concise' | 'off'
}
```

`ModelOutputFormat` is `{ type: 'text' }` or
`{ type: 'json_schema'; name: string; schema: JsonObject }`. See
[Structured Output](/en/02-agents/structured-output) for finalization behavior
in tool loops.

`RuntimeAgentBindingInput` is the same shape with `model` optional
(`{ provider: string; id?: string }`), so a binding can inherit the runtime's
default provider.

## `RuntimeAgentSession`

```ts
interface RuntimeAgentSession {
  readonly conversationId: string
  readonly isRunning: boolean
  run(input: string, options?: RuntimeAgentInvocationOptions): Promise<RuntimeAgentResponse>
  stream(input: string, options?: RuntimeAgentInvocationOptions): RuntimeAgentRunHandle
  inject(input: string): number
  snapshot(): RuntimeAgentSessionSnapshot
  compact(options?: RuntimeAgentInvocationOptions): Promise<CompactionResult | null>
  reset(): void
  close(): Promise<void>
  whenIdle(signal?: AbortSignal): Promise<void>
  imageRetentionStats(): ImageRetentionSnapshot | undefined   // undefined without imageRetention
}
```

`close()` is idempotent and fires `SessionEnd` with reason `close` once for a
started lifecycle. It rejects during active work, matching `AgentSession.close()`.
Await `whenIdle()` before retrying. After close, operations that modify or run the
session fail with `SESSION_CLOSED`. `snapshot()` remains available.
Team member views reject direct close with `TEAM_AGENT_OWNERSHIP_INVALID`.
Use `team.close()` to close member sessions.

### `RuntimeAgentSessionOptions`

```ts
{
  conversationId?: string
  tools?: readonly ToolDefinition[]        // COMBINED with definition-owned tools
  toolSources?: readonly ToolSource[]
  skills?: readonly RuntimeSkillSource[]
  memory?: MemoryBinding | false
  skillCwd?: string
  userInput?: UserInputBroker              // required for 'deep-human-in-loop'
  approvals?: ApprovalBroker
  interceptors?: readonly ToolInterceptor[]
  contextSections?: readonly ContextSection[]
  hooks?: TurnHooks
  usagePolicy?: UsagePolicy
  runtimeLimits?: RuntimeAgentLimits
  compaction?: AgentCompactionOptions | false
  imageRetention?: ImageRetentionOptions   // { keepLatest, persist?: 'keep' | 'drop-pruned', placeholder? }
  toolErrorRendering?: false | ((error: { code: string; message: string }) => string)
  strictSkillCandidates?: boolean          // default false: skip invalid skill candidates
  onSkillDiagnostic?: (diagnostic: SkillCatalogDiagnostic) => void
}
```

### `RuntimeAgentLimits`

```ts
{
  maxSteps?: number | 'auto'
  maxToolCalls?: number | 'auto'
  maxConsecutiveToolErrors?: number | 'auto'
  consecutiveToolErrorWarningAt?: number
  maxTotalTokens?: number | 'auto'
  finalReportReserveTokens?: number
  finalizeSteps?: number
  userInputTimeoutMs?: number
  maxTurnDurationMs?: number | 'auto'
  observerTimeoutMs?: number
}
```

### `'auto'` limits

`maxTurns`, `maxSteps`, and `maxTotalTokens` accept `'auto'`, which removes
**that one ceiling** — nothing else.

| Limit | Default | `'auto'` means |
| --- | --- | --- |
| `maxTurns` / `maxSteps` | `'auto'` | Completion-driven: no fixed model-step ceiling |
| `maxToolCalls` | `'auto'` | No tool-call ceiling |
| `maxTotalTokens` | `'auto'` | No aggregate token ceiling; reminders and report reserves are inactive |

Since 0.1.13 every limit that can stop a run defaults to off; set a number to
opt in. Resource guards, cancellation, compaction, loop-guard warnings, the
silent-stream `modelIdleTimeoutMs` (10 minutes), and completion checks all still
apply. A serialized session preserves `'auto'`
rather than resolving it to a number.

`finalReportReserveTokens` stops tool work with token headroom left for one
tools-disabled final report. It must be a non-negative safe integer **below**
`maxTotalTokens`, and it is ignored when `maxTotalTokens` is `'auto'` (there is
no ceiling to reserve against).

`finalizeSteps` (0–8) is how many extra steps a **deep-mode** turn may take
after a budget forced its final answer before `submit_result` was accepted. In
those steps only `submit_result` can run — every other tool, including
budget-exempt ones such as `request_user_input` or team messaging, is declined —
so the model can confirm the answer it already wrote. Deep mode defaults to `2`;
basic mode ignores it. The turn still ends with the `budget-exhausted` reason
that forced the answer, and keeps that answer if the confirmation fails. Set `0`
to end deep turns on the unconfirmed forced answer, as before.

`maxTurnDurationMs` is a wall-clock budget for a turn's work, excluding time
spent waiting for a person. When it passes, no new tool work starts and the
turn answers from what it has, like any other spent budget, instead of being
cancelled with nothing. Default `'auto'` (no time budget).

`userInputTimeoutMs` bounds how long `request_user_input` waits for a person.
It is opt-in: by default the wait has no deadline and ends when the person
answers or the run is cancelled; `maxToolDurationMs` does not bound it. When it passes, the model is told the
person did not answer and continues on stated assumptions; it is not recorded as
the person dismissing the question.

Retries that an `onRequestError` hook asks for do not count against
`maxSteps` (up to 8 per turn; further retries spend steps as before), so a
transient provider failure no longer costs the run a work step.

## Invocation and results

```ts
interface RuntimeAgentInvocationOptions {
  model?: { provider: string; id?: string }   // this call only; the agent keeps its binding
  effort?: string                             // this call only
  maxTokens?: number                          // this call only
  signal?: AbortSignal
  additionalInstructions?: string
  onEvent?: (event: RuntimeAgentRunEvent) => void | Promise<void>
}

interface RuntimeAgentResponse {
  runId: string
  traceId: string
  text: string
  usage: RuntimeRunReport['usage']
  report: RuntimeRunReport
}

interface RuntimeAgentRunHandle extends AsyncIterable<RuntimeAgentRunEvent> {
  readonly runId: string
  readonly result: Promise<RuntimeAgentResponse>
  readonly report: Promise<RuntimeRunReport>
  abort(reason?: unknown): void
}
```

### Per-call model selection

`model`, `effort`, and `maxTokens` retarget **one** call. `agent.model` still
reports the bound target, and the next call without an override uses it again,
so successive turns of one session can run on different models.

The target is resolved against the same configured routes as the binding, with
the same failures (`MODEL_ROUTE_UNAVAILABLE`, `MODEL_DEFAULT_MISSING`,
`MODEL_TARGET_INVALID`), and it is resolved **before** the run acquires
anything — an unusable target costs no request. `{ provider }` alone takes that
route's configured default model.

Switching model **drops** an inherited `effort` and `maxTokens` unless the same
call restates them: both belong to the model that offered them, and carrying an
effort onto a different ladder fails at dispatch. `effort` alone keeps the
session's model.

There is no error-time failover. When the chosen model fails, the failure
reaches the caller; retries follow the route's retry policy on the same model.
Embedding model selection is not per-call at all — a handle from
`embeddingModel()` stays in its space for its lifetime, so a retrieval index
cannot be silently queried with vectors from another model.

```ts
const session = agent.createSession()
await session.run('draft it')                                     // the bound model
await session.run('now check it', { effort: 'high' })             // same model, more effort
await session.run('summarize', { model: { provider: 'codex', id: 'gpt-reserve' } })
await session.run('continue')                                     // back to the bound model
```

### `RuntimeAgentRunEvent`

Every event carries `runId`, `traceId`, and a monotonic `sequence`.

```ts
| { type: 'commentary-delta';      text: string }
| { type: 'assistant-delta';       text: string }
| { type: 'tool-call';             callId: string; name: string; input: unknown }
| { type: 'tool-result';           callId: string; name: string
                                   status: 'completed' | 'failed' | 'aborted' | 'rejected'
                                   output: unknown }
| { type: 'assistant-native-tool'; callId: string; provider: string; name: string
                                   status: 'started' | 'completed' | 'failed' | 'unknown'
                                   input?: JsonValue; output?: JsonValue }
| { type: 'approval-request';      request: ApprovalRequest }
| { type: 'user-input-request';    request: UserInputRequest }
| { type: 'user-input-response';   requestId: string; response: UserInputDecision }
| { type: 'usage';                 usage: RuntimeRunReport['usage']; report: RuntimeRunReport }
| { type: 'error';                 error: RuntimeRunReport['errors'][number]; report: RuntimeRunReport }
```

## Turn hooks

For session lifecycle hooks (`lifecycleHooks`), see [Lifecycle Hooks](/en/02-agents/hooks).

```ts
interface TurnHooks {
  beforeStep?:     (ctx: BeforeStepContext) => Promise<StepDecision> | StepDecision
  onRequestError?: (ctx: RequestErrorContext) => Promise<'retry' | 'fail'> | 'retry' | 'fail'
  checkpoint?:     (ctx: CheckpointContext) => Promise<void> | void
  beforeCompletion?: (ctx: TurnEndContext) => Promise<void | TurnEndDecision> | void | TurnEndDecision
  onTurnEnd?:      (ctx: TurnEndContext) => Promise<void | TurnEndDecision> | void | TurnEndDecision
}

type TurnEndDecision =
  | { readonly kind: 'yield' }
  | { readonly kind: 'continue'; readonly messages: readonly UserMessage[] }

type StepDecision =
  | { kind: 'proceed'; prepend?: readonly Message[] }
  | { kind: 'reject'; reason: string }
```

## Brokers

```ts
createApprovalBroker(options?: InteractiveApprovalBrokerOptions): InteractiveApprovalBroker
fixedApprovalBroker(decision: ApprovalDecision): ApprovalBroker
createApprovalRequest(input: Omit<ApprovalRequest, 'approvalRequestId' | 'providerCallId'>): ApprovalRequest
withApprovalPersistence(broker: ApprovalBroker, store: ApprovalStateStore): ApprovalBroker

createUserInputBroker(options?: InteractiveUserInputBrokerOptions): InteractiveUserInputBroker
fixedUserInputBroker(decision: UserInputDecision): UserInputBroker
```

`ApprovalDecision` is `'allow' | 'deny' | 'abort'`. `createApprovalRequest`
mints the SDK-issued `approvalRequestId`; a broker only ever answers an id it
was given, never a provider call id. See
[Permissions](/en/03-tools/permissions) and
[Durable Execution](/en/03-tools/durable-execution).

## Low-level loop

From `@alvin0/ai-agent-sdk-core/agent`:

```ts
runAgent(options): AsyncIterable<AgentRunEvent>     // you own history
runTurn(options): AsyncIterable<AgentEvent>         // you own every boundary; ONE turn
buildTraceTree(events): TraceNode                   // immutable process tree
class History { entries(); messages(); append(); static fromSnapshot() }
class ToolRegistry { register(); }
class AgentTeam { sendMessage(); followup(); whenIdle(); messages(); }
```

## Read next

- [Tool](/en/13-api-reference/tool) · [Workflow](/en/13-api-reference/workflow) · [Memory](/en/13-api-reference/memory) · [Types](/en/13-api-reference/types)
- [Creating an Agent](/en/02-agents/creating-an-agent) — the narrative version
