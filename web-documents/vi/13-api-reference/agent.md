# `Agent`

Mọi thứ tạo, gắn, hoặc chạy một agent. Import từ `@alvin0/ai-agent-sdk-core` (hoặc
`@alvin0/ai-agent-sdk-core/agent` cho tuyến dành cho tác giả).

## Các factory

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

| Tuỳ chọn | Kiểu | Ghi chú |
| --- | --- | --- |
| `providers` | `readonly ComposableModelProviderPlugin[]` | **Bắt buộc** |
| `defaultProvider` | `string` | Tuyến dùng khi agent bỏ trống `model.provider` |
| `signal` | `AbortSignal` | Huỷ quá trình khởi động |
| `resource` | `RuntimeObservationResourceInput` | `serviceName`, `serviceVersion`, `environment`, `attributes`. Nhãn runtime (`node`/`edge`/`browser`) do SDK **tự phát hiện**, không truyền vào. |
| `observability` | `RuntimeOwnerObservabilityOptions` | Xem [Observability](/vi/13-api-reference/observability) |
| `closeTimeoutMs` | `number` | Deadline làm lắng cho `close()` |
| `startupTimeoutMs` | `number` | Deadline cho ranh giới `ready()` của provider |
| `diagnosticMaxEvents` / `diagnosticMaxBytes` | `number` | Chặn trên vòng đệm chẩn đoán |

### `RuntimeCloseReport`

```ts
{
  state: 'closed'
  quiescenceEnd: 'settled' | 'timeout' | 'caller-abort'
  deadlineReached: boolean
  activeRunsAtClose: number
  abortedRuns: number
  unsettledRuns: number                                  // > 0 là khiếm khuyết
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

`ModelOutputFormat` là `{ type: 'text' }` hoặc
`{ type: 'json_schema'; name: string; schema: JsonObject }`. Xem
[Structured Output](/vi/02-agents/structured-output) để biết hành vi kết thúc
trong tool loop.

`RuntimeAgentBindingInput` cùng hình dạng nhưng `model` là tuỳ chọn
(`{ provider: string; id?: string }`), nên một binding có thể kế thừa provider
mặc định của runtime.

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

Bạn có thể gọi `close()` nhiều lần. Nếu vòng đời đã bắt đầu, hook `SessionEnd`
chạy đúng một lần với lý do `close`. Giống `AgentSession.close()`, phương thức này
từ chối đóng khi session đang xử lý. Hãy chờ `whenIdle()` rồi gọi lại. Sau khi
đóng, các thao tác thay đổi hoặc chạy session báo lỗi `SESSION_CLOSED`. Bạn vẫn
có thể dùng `snapshot()`. Gọi trực tiếp `close()` trên session của thành viên
trong team sẽ báo lỗi `TEAM_AGENT_OWNERSHIP_INVALID`. Hãy dùng `team.close()`.

### `RuntimeAgentSessionOptions`

```ts
{
  conversationId?: string
  tools?: readonly ToolDefinition[]        // GỘP với tool do định nghĩa sở hữu
  toolSources?: readonly ToolSource[]
  skills?: readonly RuntimeSkillSource[]
  memory?: MemoryBinding | false
  skillCwd?: string
  userInput?: UserInputBroker              // bắt buộc với 'deep-human-in-loop'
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

### Giới hạn `'auto'`

`maxTurns`, `maxSteps` và `maxTotalTokens` nhận `'auto'`, tức bỏ **đúng một
trần đó** — không bỏ gì khác.

| Giới hạn | Mặc định | `'auto'` nghĩa là |
| --- | --- | --- |
| `maxTurns` / `maxSteps` | `'auto'` | Chạy theo tiêu chí hoàn thành: không có trần số bước model |
| `maxToolCalls` | `'auto'` | Không có trần số tool |
| `maxTotalTokens` | `'auto'` | Không có trần token tổng; nhắc token và phần dự trữ báo cáo không hoạt động |

Từ 0.1.13, mọi giới hạn có thể dừng lượt chạy mặc định tắt; đặt một con số để
bật. Các chốt tài nguyên, huỷ, nén ngữ cảnh, cảnh báo chống lặp,
`modelIdleTimeoutMs` cắt stream im lặng (10 phút) và kiểm tra hoàn thành đều vẫn
còn hiệu lực. Session được tuần tự hoá giữ nguyên
`'auto'` chứ không quy về một con số.

`finalReportReserveTokens` dừng công việc tool khi vẫn còn dư token cho một báo
cáo cuối không dùng tool. Nó phải là số nguyên an toàn không âm và **nhỏ hơn**
`maxTotalTokens`, và bị bỏ qua khi `maxTotalTokens` là `'auto'` (không có trần
nào để dự trữ).

`finalizeSteps` (0–8) là số bước thêm mà một turn **deep mode** được chạy sau
khi budget buộc nó trả lời trước khi `submit_result` được chấp nhận. Trong các
bước đó chỉ `submit_result` được chạy — mọi tool khác, kể cả tool miễn budget
như `request_user_input` hay nhắn tin trong team, đều bị từ chối — để model xác
nhận câu trả lời đã viết. Deep mode mặc định `2`; basic mode bỏ qua. Turn vẫn
kết thúc với lý do `budget-exhausted` đã buộc câu trả lời, và giữ câu trả lời đó
nếu bước xác nhận lỗi. Đặt `0` để deep mode kết thúc ở câu trả lời chưa xác
nhận như trước.

`maxTurnDurationMs` là ngân sách thời gian thực cho công việc của một turn,
không tính thời gian chờ người dùng. Khi hết, turn không bắt đầu thêm tool nào
và trả lời từ những gì đã có, như mọi budget khác, thay vì bị huỷ mà không có
câu trả lời. Mặc định `'auto'` (không giới hạn thời gian).

`userInputTimeoutMs` giới hạn thời gian `request_user_input` chờ một người trả
lời. Đây là tùy chọn: mặc định việc chờ không có deadline và kết thúc khi người
dùng trả lời hoặc lượt chạy bị huỷ; `maxToolDurationMs` không giới hạn nó. Khi hết hạn, model được báo
là người dùng chưa trả lời và tiếp tục với giả định đã nêu rõ; việc này không bị
ghi nhận là người dùng bỏ qua câu hỏi.

Các lần retry do hook `onRequestError` yêu cầu không tính vào `maxSteps` (tối
đa 8 lần mỗi turn; quá mức đó retry vẫn tốn bước như cũ), nên một lỗi provider
tạm thời không còn làm run mất một bước làm việc.

## Lời gọi và kết quả

```ts
interface RuntimeAgentInvocationOptions {
  model?: { provider: string; id?: string }   // chỉ lời gọi này; agent giữ nguyên binding
  effort?: string                             // chỉ lời gọi này
  maxTokens?: number                          // chỉ lời gọi này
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

### Chọn model theo từng lời gọi

`model`, `effort`, `maxTokens` chỉ đổi hướng **một** lời gọi. `agent.model` vẫn
báo target đã bind, và lời gọi kế tiếp không override sẽ dùng lại nó, nên các
lượt liên tiếp trong cùng một session có thể chạy trên các model khác nhau.

Target được phân giải trên đúng tập route đã cấu hình như lúc bind, với cùng bộ
lỗi (`MODEL_ROUTE_UNAVAILABLE`, `MODEL_DEFAULT_MISSING`, `MODEL_TARGET_INVALID`),
và phân giải **trước** khi run chiếm bất kỳ tài nguyên nào — target không dùng
được thì không tốn request nào. Chỉ `{ provider }` thì lấy default model của
route đó.

Đổi model sẽ **bỏ** `effort` và `maxTokens` kế thừa trừ khi chính lời gọi đó nêu
lại: cả hai thuộc về model đã cung cấp chúng, mang effort sang ladder khác sẽ lỗi
lúc dispatch. Chỉ `effort` thì giữ nguyên model của session.

Không có failover khi lỗi. Model đã chọn lỗi thì lỗi nổi lên tới caller; retry đi
theo retry policy của route trên cùng model đó. Phía embedding không có override
theo lời gọi: handle từ `embeddingModel()` giữ nguyên space suốt vòng đời, nên
một index retrieval không thể bị truy vấn âm thầm bằng vector của model khác.

```ts
const session = agent.createSession()
await session.run('soạn đi')                                      // model đã bind
await session.run('kiểm lại', { effort: 'high' })                 // cùng model, effort cao hơn
await session.run('tóm tắt', { model: { provider: 'codex', id: 'gpt-reserve' } })
await session.run('tiếp tục')                                     // trở lại model đã bind
```

### `RuntimeAgentRunEvent`

Mọi sự kiện đều mang `runId`, `traceId`, và `sequence` tăng đơn điệu.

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

## Turn hook

Với lifecycle hook của session (`lifecycleHooks`), xem [Lifecycle Hooks](/vi/02-agents/hooks).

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

`ApprovalDecision` là `'allow' | 'deny' | 'abort'`. `createApprovalRequest`
sinh ra `approvalRequestId` do SDK cấp; broker chỉ trả lời id được cấp, không
bao giờ dùng id lời gọi của nhà cung cấp. Xem
[Permissions](/vi/03-tools/permissions) và
[Durable Execution](/vi/03-tools/durable-execution).

## Vòng lặp tầng thấp

Từ `@alvin0/ai-agent-sdk-core/agent`:

```ts
runAgent(options): AsyncIterable<AgentRunEvent>     // bạn sở hữu lịch sử
runTurn(options): AsyncIterable<AgentEvent>         // bạn sở hữu mọi ranh giới; MỘT lượt
buildTraceTree(events): TraceNode                   // cây tiến trình bất biến
class History { entries(); messages(); append(); static fromSnapshot() }
class ToolRegistry { register(); }
class AgentTeam { sendMessage(); followup(); whenIdle(); messages(); }
```

## Đọc tiếp

- [Tool](/vi/13-api-reference/tool) · [Workflow](/vi/13-api-reference/workflow) · [Memory](/vi/13-api-reference/memory) · [Types](/vi/13-api-reference/types)
- [Creating an Agent](/vi/02-agents/creating-an-agent) — bản kể chuyện
