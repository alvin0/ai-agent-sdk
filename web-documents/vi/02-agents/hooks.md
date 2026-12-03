# Lifecycle Hooks

Lifecycle hook chạy code của bạn tại các thời điểm có tên trong vòng đời của
agent — session bắt đầu, người dùng gửi prompt, một tool sắp chạy, model muốn
dừng. Mỗi sự kiện nhận một danh sách handler, được lọc bằng matcher. Một handler
có thể quan sát sự kiện, thêm ngữ cảnh cho model, viết lại đầu vào, hoặc chặn
hành động.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const readOnly = defineHooks({
  PreToolUse: [{
    matcher: 'delete_file|move_file',
    handler: ({ toolName }) => ({ decision: 'deny', reason: `${toolName} is disabled here.` }),
  }],
})
```

Tên sự kiện và các trường đầu ra theo
[tài liệu hooks của Claude Code](https://code.claude.com/docs/en/hooks). Hook là
tính năng mới trong 0.1.19. Chúng được biên dịch xuống chính pipeline tool
interceptor, turn hook và phê duyệt sẵn có, nên quyết định của hook đi qua cùng
đường chính sách với quyết định bạn viết trong code.

## Hook, interceptor, phê duyệt, turn hook

| Cơ chế | Dùng cho | Hình dạng |
| --- | --- | --- |
| `lifecycleHooks` | Chính sách, audit và chèn ngữ cảnh theo tên sự kiện. Có thể nạp từ tệp settings hoặc chạy ngoài tiến trình. | Nhiều handler cho mỗi sự kiện. Chúng chạy đồng thời và đầu ra được gộp lại. |
| `interceptors` | Middleware có thứ tự quanh một lời gọi tool, kể cả bọc chính `execute` | Một chuỗi lồng nhau. Thứ tự được bảo đảm. |
| `approvals` | Quyết định mà một người (hoặc broker cố định khi test) phải đưa ra cho một `ask` | Một broker cho mỗi session. |
| `hooks` | Điều khiển chính vòng lặp lượt: `beforeStep`, `onRequestError`, `checkpoint`, `beforeCompletion`, `onTurnEnd` | Một hàm cho mỗi vị trí. Xem [Lifecycle](/vi/02-agents/lifecycle#turn-hook). |

`lifecycleHooks` và `hooks` là hai tuỳ chọn riêng, và bạn có thể dùng cả hai.
Khi đặt cả hai, `beforeCompletion` của bạn chạy trước. Nếu nó trả về một quyết
định, các hook `Stop` không chạy cho ứng viên hoàn tất đó.

Hãy dùng interceptor khi cần thứ tự giữa các handler. Không có thứ tự nào được
bảo đảm giữa các lifecycle handler.

## Bắt đầu nhanh: chặn một tool nguy hiểm

```ts
import { defineAgent, defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = defineAgent({
  id: 'files',
  instructions: 'Help the user manage project files.',
  provider: 'openai',
  model: 'gpt-6-luna',
})

const session = agent.createSession({
  registry,
  tools: [readFile, writeFile, deleteFile],
  lifecycleHooks: defineHooks({
    PreToolUse: [{
      id: 'no-deletes',
      matcher: 'delete_file',
      onFailure: 'block',
      handler: () => ({ decision: 'deny', reason: 'Deleting files is disabled in this workspace.' }),
    }],
  }),
})

try {
  await session.run('Remove the stale build output.')
} finally {
  await session.close()
}
```

Một lời gọi bị từ chối trở thành một tool failure. Model đọc `reason` và có thể
thử cách khác. Lượt của nó vẫn tiếp tục. `onFailure: 'block'` khiến guard
fail-closed. Nếu handler ném lỗi hoặc quá hạn, lời gọi vẫn bị từ chối.

`defineHooks` trả lại nguyên đối số. Nó tồn tại để mỗi handler nhận đúng kiểu
`HookInput` và `HookOutput` của sự kiện mình.

## Cấu hình `lifecycleHooks`

`lifecycleHooks` nhận một `HooksConfig` hoặc một mảng các `HooksConfig`. Mảng
cho phép bạn kết hợp một module chính sách, một tệp settings và phần bổ sung
riêng cho session mà không phải tự gộp object.

| Ở đâu | Tuỳ chọn |
| --- | --- |
| Session của `defineAgent()` | `agent.createSession({ registry, lifecycleHooks })` và `agent.resumeSession({ snapshot, registry, lifecycleHooks })` |
| Vòng lặp mức thấp | `runAgent({ registry, history, config, lifecycleHooks })` |
| Managed team | `createManagedAgentTeam({ lifecycleHooks })` cho lead và mọi worker. Thêm hook theo vai trò trong `leadSessionOptions.lifecycleHooks` hoặc `workerSessionOptions.lifecycleHooks` (cũng có thể trả về từ `workerSessionOptionsFactory`). Đăng ký ở mức team đứng trước. |

Bạn có thể truyền `lifecycleHooks` khi định nghĩa agent bằng `runtime.agent(...)`
hoặc khi gọi `createSession()` hay `resumeSession(snapshot, options)`. Các hook ở
định nghĩa agent được đăng ký trước các hook của session. Mỗi thành viên của
runtime team cũng có thể truyền hook trong phần tuỳ chọn `session`.

Gọi `await session.close()` để đóng hẳn session. Nếu vòng đời đã bắt đầu,
`SessionEnd` chạy đúng một lần với lý do `close`. Với session của thành viên trong
team, hãy gọi `team.close()`. Dùng `reset()` nếu muốn lượt chạy kế tiếp bắt đầu
một vòng đời mới. Chỉ bỏ tham chiếu đến session thì không kích hoạt `SessionEnd`.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = runtime.agent({ id: 'reviewer', instructions: 'Xem xét yêu cầu.' })
const lifecycleHooks = defineHooks({
  SessionStart: [{ handler: ({ source }) => { console.log(source) } }],
})
const session = agent.createSession({ lifecycleHooks })
await session.run('Xem xét các thay đổi mới nhất.')
```

```ts
import { createManagedAgentTeam, defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const team = createManagedAgentTeam({
  registry,
  lead,
  lifecycleHooks: [auditHooks, readOnly],              // lead and workers
  workerSessionOptions: {
    lifecycleHooks: defineHooks({
      SubagentStart: [{ handler: ({ agentId, task }) => ({ systemMessage: `${agentId}: ${task ?? ''}` }) }],
    }),
  },
})
```

`runAgent` coi mỗi lần gọi là một session độc lập. `SessionStart` chạy khi lần
gọi bắt đầu và `SessionEnd` chạy khi nó kết thúc. Dùng lại cùng một `History`
qua các lần gọi để `PreModelSwitch` có thể so sánh model.

Mỗi handler nhận `HookInput<Event>`. Nó mang `hookEventName`, một `AbortSignal`,
và `conversationId`, `runId`, `turn`, `step` khi đã biết. Handler bên trong một
managed worker còn nhận `agentId` và `agentType`. Lời gọi tool do một program
tool tạo ra mang `parentCallId`. Handler có thể không trả về gì hoặc trả về
`HookOutput<Event>`, trực tiếp hoặc qua promise.

### Đọc `systemMessage`

`systemMessage` đi tới ứng dụng của bạn, không bao giờ tới model. Nó xuất hiện
dưới dạng sự kiện lượt chạy `hook-system-message`:

```ts
await session.run('Verify the supplied account.', {
  onEvent: event => {
    if (event.type === 'hook-system-message') ui.notice(`[${event.hookEventName}] ${event.message}`)
  },
})
```

Kiểu của sự kiện là `HookMessageEvent`. Nó thuộc `AgentRunEvent`, nên cũng xuất
hiện khi bạn lặp qua `runAgent` hoặc stream của session.

## Matcher

`matcher` của một đăng ký được so với một trường của đầu vào sự kiện, gọi là
chủ thể của sự kiện:

| `matcher` | Khớp với |
| --- | --- |
| bỏ trống hoặc `'*'` | Mọi chủ thể |
| `'write_file'` | Đúng `write_file`. Phân biệt hoa thường. |
| `'write_file\|delete_file'` | Bất kỳ tên nào trong danh sách ngăn cách bằng `\|`, mỗi tên khớp chính xác |
| `/^crm_/` | Mọi chủ thể mà RegExp khớp. Phép khớp không neo, nên hãy tự thêm `^` và `$`. |

`HOOK_MATCH_FIELD` định nghĩa chủ thể của từng sự kiện:

| Trường chủ thể | Sự kiện |
| --- | --- |
| `toolName` | `PreToolUse`, `PermissionRequest`, `PermissionDenied`, `PostToolUse`, `PostToolUseFailure` |
| `source` | `SessionStart` (`startup`, `resume`) |
| `reason` | `SessionEnd` (`close`, `reset`, `error`, `other`) |
| `trigger` | `PreCompact`, `PostCompact` (`pressure`, `context-overflow`, `manual`) |
| `agentType` | `SubagentStart`, `SubagentStop` |
| `error.code` | `StopFailure` |
| `loadReason` | `InstructionsLoaded` (`session-start`, `skill-activated`, `lazy`) |
| `toModel` | `PreModelSwitch`, `PostModelSwitch` |
| `notificationType` | `Notification` (`approval-pending`, `user-input-requested`, `budget-warning`, `other`) |

`UserPromptSubmit`, `PostToolBatch`, `Stop`, `TaskCreated` và `TaskCompleted`
không có chủ thể. Matcher của chúng bị bỏ qua và mọi đăng ký đều chạy. Nếu chủ
thể của sự kiện bị thiếu, chẳng hạn một `StopFailure` không có mã lỗi, chỉ các
đăng ký không có matcher hoặc có `'*'` mới chạy.

## Sự kiện

Cả 21 tên nằm trong `HOOK_EVENT_NAMES`. Mọi sự kiện cũng nhận các đầu ra chung
`continue`, `stopReason` và `systemMessage`. Cột cuối chỉ liệt kê các đầu ra
riêng của sự kiện đó.

| Sự kiện | Chạy khi | Chủ thể | Đầu ra có thể làm gì |
| --- | --- | --- | --- |
| `SessionStart` | Lượt chạy đầu tiên của session mới (`startup`) hoặc được khôi phục (`resume`) | `source` | `additionalContext` |
| `SessionEnd` | Một session đã bắt đầu bị đóng, reset hoặc gặp lỗi lượt chạy | `reason` | — |
| `UserPromptSubmit` | Đầu vào người dùng được nhận, kể cả đầu vào inject khi lượt chạy đang diễn ra | — | `block` kết thúc lượt chạy. `updatedPrompt` thay văn bản. `additionalContext` |
| `PreToolUse` | Sau khi đối số được parse, trước interceptor của ứng dụng | `toolName` | `deny`, `ask` hoặc `allow`. `updatedArgs`. `additionalContext` |
| `PermissionRequest` | Chính sách tool yêu cầu phê duyệt (`ask`) | `toolName` | `allow` chạy lời gọi mà không qua broker. `deny` từ chối. `abort` rút lại lượt. `updatedArgs` |
| `PermissionDenied` | Một hook, interceptor hoặc người phê duyệt đã từ chối lời gọi | `toolName` | `additionalContext` |
| `PostToolUse` | Tool trả về kết quả thành công | `toolName` | `block` ẩn kết quả. `updatedResult` thay kết quả. `additionalContext` |
| `PostToolUseFailure` | Tool trả về kết quả lỗi | `toolName` | `additionalContext` |
| `PostToolBatch` | Một lô kết quả tool của scheduler đã được ghi nhận | — | `block` kết thúc lượt chạy. `additionalContext` |
| `Stop` | Model muốn tự dừng (ở chế độ deep, sau bước tự kiểm tra) | — | `block` giữ model làm tiếp, và `reason` trở thành chỉ dẫn kế tiếp của nó |
| `StopFailure` | Lỗi model hoặc lỗi runtime của lượt đã kết thúc lượt | `error.code` | — |
| `PreCompact` | Một lần nén sắp bắt đầu | `trigger` | `block` bỏ qua lần nén này. `customInstructions` |
| `PostCompact` | Bản tóm tắt nén đã được ghi | `trigger` | `additionalContext` |
| `SubagentStart` | Một managed worker bắt đầu lượt chạy, kể cả lượt được đánh thức bởi tin nhắn trong team | `agentType` | `block` kết thúc lượt chạy của worker. `additionalContext` |
| `SubagentStop` | Một managed worker tới ứng viên hoàn tất hoặc lượt kết thúc | `agentType` | `block` giữ worker làm tiếp |
| `TaskCreated` | Một task trên collaboration board sắp được tạo | — | `block` từ chối thay đổi |
| `TaskCompleted` | Một task trên collaboration board sắp được đánh dấu hoàn thành | — | `block` từ chối thay đổi |
| `InstructionsLoaded` | Chỉ dẫn của agent, chỉ dẫn theo lượt chạy hoặc một skill vừa kích hoạt sắp tới model | `loadReason` | — |
| `PreModelSwitch` | Một lượt chạy sau dùng provider hoặc model ID khác | `toModel` | `deny` làm lượt chạy thất bại trước khi gửi (`LIFECYCLE_MODEL_SWITCH_DENIED`). `allow` |
| `PostModelSwitch` | Gắn kết model mới đã được chấp nhận | `toModel` | `additionalContext` |
| `Notification` | Một yêu cầu phê duyệt đang chờ, chế độ deep hỏi người dùng, hoặc có cảnh báo ngân sách | `notificationType` | — |

Lưu ý về các sự kiện tool:

- `allow` của `PreToolUse` nghĩa là "không phản đối". Lời gọi vẫn đi qua
  interceptor và chính sách phê duyệt của bạn. Để duyệt một lời gọi mà không
  qua broker, hãy trả `allow` từ `PermissionRequest`. `ask` biến `allow` của
  interceptor thành một yêu cầu phê duyệt. `deny` từ interceptor vẫn có hiệu
  lực.
- `updatedArgs` thay toàn bộ object đối số. `parse` của tool kiểm tra lại nó,
  và các bước chính sách sau thấy giá trị mới, nên việc viết lại không thể bỏ
  qua kiểm tra. Giá trị thay thế từ `PermissionRequest` được kiểm tra lại với
  chính sách trước-tool, với việc viết lại bị tắt cho lần kiểm tra đó.
- `PostToolUse` chạy sau khi tool đã thực thi. Dùng `updatedResult` để che dữ
  liệu trước khi model hoặc kết quả tool cuối cùng thấy nó. `block` biến lời
  gọi thành một tool failure có nội dung là `reason` của bạn.

```ts
const redactEmails = defineHooks({
  PostToolUse: [{
    matcher: /^crm_/,
    onFailure: 'block',
    handler: ({ result }) => ({
      updatedResult: result.content.map(block => block.type === 'text'
        ? { ...block, text: block.text.replace(/[\w.+-]+@[\w-]+\.[\w.]+/g, '[email]') }
        : block),
    }),
  }],
})
```

## Khi nhiều handler cùng khớp

Mọi handler khớp đều bắt đầu cùng lúc. Kết quả được gộp theo thứ tự cấu hình,
rồi theo thứ tự đăng ký:

| Đầu ra | Quy tắc gộp |
| --- | --- |
| `decision` của `PreToolUse` | `deny` > `ask` > `allow` |
| `decision` của `PermissionRequest` | `abort` > `deny` > `allow` |
| `decision` của `PreModelSwitch` | `deny` > `allow` |
| `decision: 'block'` (sự kiện khác) | Bất kỳ `block` nào cũng thắng |
| `reason` | Lấy từ đăng ký đầu tiên ở mức ưu tiên thắng |
| `additionalContext` | Mọi giá trị được nối theo thứ tự và thêm thành một message nguồn app trước yêu cầu model kế tiếp |
| `customInstructions` | Nối theo thứ tự |
| `updatedArgs`, `updatedPrompt`, `updatedResult` | Giá trị giống nhau được chấp nhận. Giá trị khác nhau là lỗi cho mọi handler đã ghi, và `onFailure` của từng handler được áp dụng. |
| `continue: false` | Kết thúc lượt chạy sau sự kiện hiện tại. Lượt chạy thất bại với mã `LIFECYCLE_HOOK_STOP` và `stopReason` của bạn làm thông điệp. |
| `systemMessage` | Mỗi giá trị được phát thành một sự kiện `hook-system-message` riêng |

`block` từ `UserPromptSubmit`, `PostToolBatch` hoặc `SubagentStart` cũng kết
thúc lượt chạy với `LIFECYCLE_HOOK_STOP`. `abort` từ `PermissionRequest` rút lại
lượt, và lượt chạy bị reject với `reason` của bạn.

## Thời hạn và lỗi

Mỗi handler có thời hạn riêng. Mặc định là `DEFAULT_HOOK_TIMEOUT_MS` (60 giây).
Đặt `timeoutMs` để đổi. Huỷ lượt chạy hoặc quá hạn sẽ abort `input.signal`. Hãy
truyền signal đó cho mọi I/O mà handler khởi động. Thời hạn chỉ dừng việc SDK
chờ. Công việc phớt lờ signal vẫn tiếp tục chạy.

Phần thân phản hồi của hook HTTP có giới hạn mặc định là 1 MiB (`maxOutputBytes`).

Ném lỗi, quá hạn hoặc trả về đầu ra không hợp lệ đều là lỗi handler. Lỗi được
ghi log và ghi nhận thành một lỗi thao tác `hook`. Chi tiết lỗi không được gửi
tới model. `onFailure` quyết định bước tiếp theo:

| `onFailure` | Hiệu ứng |
| --- | --- |
| `'ignore'` (mặc định) | Tiếp tục như thể handler không trả về gì |
| `'block'` | Dùng quyết định chặn của sự kiện: `deny` cho `PreToolUse`, `PermissionRequest` và `PreModelSwitch`, `block` cho các sự kiện chặn khác. Không có tác dụng với sự kiện không thể chặn. |

Dùng `'block'` cho guard và che dữ liệu, nơi một handler hỏng không được để hành
động lọt qua.

Handler nhận bản sao dữ liệu sự kiện qua `structuredClone`, vốn không giữ lại
prototype tùy chỉnh hay hàm, và sự kiện có hỗ trợ quyết định sẽ bị chặn nếu
không thể sao chép đầu vào.

## Handler async

```ts
PostToolUse: [{ async: true, handler: input => audit.write(input) }]
```

Một đăng ký `async: true` chạy nền, và sự kiện không chờ nó. Quyết định và phần
viết lại của nó bị bỏ qua. Chỉ `systemMessage` và `additionalContext` được dùng,
và chúng được giao ở bước model kế tiếp sau khi handler xong. Đầu ra còn đang
chờ khi lượt chạy kết thúc có thể được lượt chạy sau của session nhận. `reset()`
và `close()` huỷ các handler nền và bỏ đầu ra đang xếp hàng của chúng.

Giữ hook phê duyệt và hook che dữ liệu ở dạng đồng bộ. Chỉ handler đồng bộ mới
ảnh hưởng được lời gọi hiện tại.

## Giới hạn tiếp tục của Stop

`block` từ `Stop` (hoặc `SubagentStop`) gửi `reason` tới model dưới dạng message
nguồn app và giữ lượt tiếp tục khi còn ngân sách. Reason cũng được phát thành
`hook-system-message`. `input.stopHookActive` là `true` khi một hook đã buộc
tiếp tục trong lượt chạy này.

```ts
const requireTests = defineHooks({
  Stop: [{
    handler: ({ lastAssistantMessage, stopHookActive }) => {
      if (stopHookActive || lastAssistantMessage.includes('Tests passed')) return
      return { decision: 'block', reason: 'Run the test suite and report the result before finishing.' }
    },
  }],
})
```

Một lượt chạy cho phép tối đa `DEFAULT_STOP_HOOK_CONTINUATION_LIMIT` (8) lần
tiếp tục từ `Stop` và `SubagentStop` cộng lại. Sau đó `Stop` vẫn chạy nhưng
`block` bị bỏ qua. Dùng `stopHookActive` để chỉ phản đối một lần.

## Handler ngoài tiến trình

`@alvin0/ai-agent-sdk-hooks-node` (Node 22.12+) bọc lệnh shell và endpoint HTTP
thành handler. Nó dùng wire protocol của Claude Code, nên các script hook Claude
Code có sẵn chạy được mà không cần sửa.

```bash
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-hooks-node
```

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'
import { commandHook, httpHook, loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'

const session = agent.createSession({
  registry,
  lifecycleHooks: [
    loadHooksSettings({
      files: ['.claude/settings.json'],
      projectDir: process.cwd(),
      onDiagnostic: diagnostic => console.warn(diagnostic),
    }),
    defineHooks({
      PreToolUse: [{
        matcher: 'run_command',
        onFailure: 'block',
        handler: commandHook<'PreToolUse'>({ command: process.execPath, args: ['./hooks/guard.mjs'], timeoutMs: 5_000 }),
      }],
      PostToolUse: [{
        async: true,
        handler: httpHook<'PostToolUse'>({
          url: 'https://audit.example.com/hooks',
          headers: { Authorization: 'Bearer ${AUDIT_TOKEN}' },
          allowedEnvVars: ['AUDIT_TOKEN'],
        }),
      }],
    }),
  ],
})
```

- `commandHook({ command, args })` chạy chương trình trực tiếp. Dùng
  `{ command, shell }` để chạy một chuỗi lệnh qua shell: `shell` có thể là
  `'bash'`, `'powershell'` hoặc `true` cho shell của nền tảng. Trên Windows,
  tệp `.cmd` và `.bat` cần dạng shell. Tiến trình con chạy trong thư mục dự án,
  kế thừa môi trường của host và nhận `HOOK_PROJECT_DIR`.
- `httpHook({ url })` gửi POST cùng JSON đó và từ chối redirect. Giá trị header
  chỉ mở rộng `$VAR` và `${VAR}` cho các tên có trong `allowedEnvVars`.
- `loadHooksSettings({ files })` chỉ đọc các tệp bạn truyền vào, phân giải từ
  `projectDir`. Không có hộp thoại tin cậy, nên hãy rà mọi lệnh và URL trong các
  tệp đó trước khi nạp.

Tệp settings dùng bố cục của Claude Code. `timeout` tính bằng giây:

```json
{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "run_command|write_file",
        "hooks": [
          {
            "type": "command",
            "command": "node",
            "args": ["${HOOK_PROJECT_DIR}/hooks/guard.mjs"],
            "timeout": 5,
            "onFailure": "block"
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "*",
        "hooks": [
          {
            "type": "http",
            "url": "https://audit.example.com/hooks",
            "headers": { "Authorization": "Bearer ${AUDIT_TOKEN}" },
            "allowedEnvVars": ["AUDIT_TOKEN"],
            "async": true
          }
        ]
      }
    ]
  }
}
```

Trong tệp settings, matcher chỉ gồm tên, khoảng trắng, `,` và `|` là danh sách
tên khớp chính xác. Mọi thứ khác được biên dịch thành RegExp. Lệnh shell mặc
định dùng Bash. Đăng ký trùng lặp giữa các tệp bị loại bỏ. `"disableAllHooks": true`
trong bất kỳ tệp nào sẽ tắt toàn bộ cấu hình đã gộp. Sự kiện lạ, mục sai định
dạng và khoá đầu ra lạ được báo qua `onDiagnostic`.

### Wire protocol

Mỗi handler nhận một object JSON: qua stdin với command, hoặc làm body của
request với HTTP. Tên trường ở dạng snake_case: `hook_event_name`, `session_id`,
`cwd`, `tool_name`, `tool_input`, `tool_use_id`, `tool_response`, v.v. Đối số và
kết quả tool giữ nguyên khoá gốc.

| Kết quả của command | Ý nghĩa |
| --- | --- |
| Exit 0 với một object JSON | Được ánh xạ thành đầu ra hook. Dùng `decision`/`reason`/`continue`/`systemMessage` ở mức trên cùng hoặc `hookSpecificOutput` (`permissionDecision`, `updatedInput`, `updatedToolOutput`, `additionalContext` và các trường khác). |
| Exit 0 với văn bản thường | Thành `additionalContext` cho `SessionStart`, `UserPromptSubmit` và `PostModelSwitch`, hoặc `customInstructions` cho `PreCompact`. Bị bỏ qua ở nơi khác. |
| Exit 2 | Từ chối hoặc chặn, với stderr làm reason. Ở sự kiện không thể chặn, stderr khác rỗng thành `systemMessage`. |
| Mã thoát khác, lỗi spawn hoặc quá hạn | Ném `HookHandlerError`, nên `onFailure` của đăng ký được áp dụng |

Hook HTTP có thể trả body rỗng hoặc một object JSON. Mã trạng thái lỗi, redirect
và body không hợp lệ là lỗi handler.

```js
// hooks/guard.mjs
import { readFileSync } from 'node:fs'

const input = JSON.parse(readFileSync(0, 'utf8'))
if (/\brm\s+-rf\b/.test(String(input.tool_input?.command ?? ''))) {
  console.error('Recursive deletes are not allowed.')
  process.exit(2)
}
```

[README của hooks-node](https://github.com/alvin0/ai-agent-sdk/blob/main/packages/hooks-node/README.md)
có bảng đầu vào và phản hồi theo từng sự kiện cho cả 21 sự kiện.

## Bảo mật

Hook là code ứng dụng được tin cậy. Chúng thấy prompt chưa che, đối số tool đã
parse và kết quả tool. Command hook kế thừa môi trường của host, kể cả mọi thông
tin xác thực trong đó.

- Đặt phân quyền ở `PreToolUse` hoặc `PermissionRequest`, với
  `onFailure: 'block'`. `allow` từ `PermissionRequest` trả lời yêu cầu phê
  duyệt, nên hãy kiểm soát ai được đăng ký các handler đó.
- Việc che dữ liệu ở `PostToolUse` diễn ra sau khi tool đã chạy. Lịch sử có từ
  trước và log tool của riêng bạn vẫn có thể chứa dữ liệu gốc.
- `updatedPrompt` của `UserPromptSubmit` đổi thứ model thấy. Với đầu vào đã nằm
  trong lịch sử, message đã lưu được thay trong góc nhìn mà model thấy.

## Export

Từ `@alvin0/ai-agent-sdk-core/agent`: `defineHooks`, `HOOK_EVENT_NAMES`,
`HOOK_MATCH_FIELD`, `DEFAULT_HOOK_TIMEOUT_MS`,
`DEFAULT_STOP_HOOK_CONTINUATION_LIMIT`, và các kiểu `HooksConfig`,
`LifecycleHooksConfig`, `HookRegistration`, `HookHandler`, `HookInput`,
`HookOutput`, `HookEventName`, `HookEventInputMap`, `HookEventOutputMap`,
`HookBaseInput`, `HookCommonOutput`, `HookErrorInfo`, `HookFailurePolicy`,
`HookMessageEvent`.

Từ `@alvin0/ai-agent-sdk-hooks-node`: `commandHook`, `httpHook`,
`loadHooksSettings`, `HookHandlerError`, và các kiểu `CommandHookOptions`,
`HttpHookOptions`, `LoadHooksSettingsOptions`, `HookDiagnostic`.

## Đọc tiếp

- [Lifecycle](/vi/02-agents/lifecycle) — turn hook và vòng đời session
- [Permissions](/vi/03-tools/permissions) — interceptor và approval broker
- [Core API](/vi/13-api-reference/core) — entrypoint `/agent`
