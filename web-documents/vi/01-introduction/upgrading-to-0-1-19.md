# Nâng cấp lên 0.1.19

Nâng cấp đồng loạt các package SDK lên **0.1.19**. Workspace có 32 manifest
package, trong đó 31 package được publish; `testkit` vẫn là private. Bản này có
ba package mới: `@alvin0/ai-agent-sdk-hooks-node`,
`@alvin0/ai-agent-sdk-code-mode` và `@alvin0/ai-agent-sdk-code-mode-quickjs`.
Một lần push lên `main` kích hoạt bước publish có kiểm soát, còn chạy Release
thủ công mặc định là dry run.

Mục 0.1.19 trong `CHANGELOG.md` của repository là nguồn chính thức. Hướng dẫn
này nêu những điểm mà ứng dụng cần kiểm tra. Mọi tính năng mới trong bản này đều
phải bật chủ động: ứng dụng không đặt option mới nào sẽ giữ nguyên hành vi của
0.1.18.

## Thay đổi phá vỡ tương thích với program grant

Các thay đổi này chỉ ảnh hưởng ứng dụng dùng code mode thử nghiệm
(`experimentalCodeMode`) hoặc program grant cấp thấp (`experimentalPrograms`):

- `toolChoice` ép buộc mà trỏ tới một child tool bị ẩn sau program grant giờ ném
  `TypeError` trước khi gửi bất kỳ request nào tới model. Hãy ép buộc program
  tool đang hiển thị. Managed lead được phép ép buộc program tool hiển thị.
- Một explicit grant đang hoạt động mà nêu tên native tool (tool do provider thực
  thi) giờ ném `TypeError`. Native tool luôn hiển thị với model; hãy bỏ chúng
  khỏi grant.

## Mới: lifecycle hooks

Truyền `lifecycleHooks` vào session của `defineAgent()` (`agent.createSession`), `runAgent` hoặc managed team
để quan sát hay điều khiển 21 sự kiện vòng đời, từ `SessionStart` tới
`PostToolUse`, `Stop` và `PreCompact`. Hook chạy trên pipeline interceptor, turn
hook và approval sẵn có, nên quyết định của hook đi qua cùng đường chính sách như
một lời gọi trực tiếp.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const session = agent.createSession({
  registry,
  lifecycleHooks: defineHooks({
    PreToolUse: [{
      matcher: 'delete_file|remove_directory',
      onFailure: 'block',
      handler: () => ({ decision: 'deny', reason: 'This session is read-only.' }),
    }],
  }),
})
```

`lifecycleHooks` tách biệt với option `hooks` hiện có của session
(`beforeCompletion`, `onTurnEnd` và các turn hook khác); option đó không đổi.
Handler ném lỗi hoặc quá hạn (mặc định 60 s) sẽ bị bỏ qua, trừ khi registration
đặt `onFailure: 'block'`. Output `systemMessage` tới ứng dụng dưới dạng run event
`hook-system-message` và không bao giờ tới model. Bạn có thể truyền `lifecycleHooks`
vào `runtime.agent(...)`, `createSession(...)` hoặc `resumeSession(snapshot, ...)`.
Các hook ở định nghĩa agent được đăng ký trước các hook của session.

```ts
import { defineHooks } from '@alvin0/ai-agent-sdk-core/agent'

const agent = runtime.agent({ id: 'reviewer', instructions: 'Xem xét yêu cầu.' })
const lifecycleHooks = defineHooks({
  SessionStart: [{ handler: ({ source }) => { console.log(source) } }],
})
const session = agent.createSession({ lifecycleHooks })
await session.run('Xem xét các thay đổi mới nhất.')
```

Xem [Lifecycle Hooks](/vi/02-agents/hooks) để biết đầy đủ sự kiện, matcher và quy tắc
gộp kết quả.

Các session do `createSession()` hoặc `resumeSession()` trả về giờ có phương thức
`close()`. Nếu vòng đời đã bắt đầu, phương thức này chạy `SessionEnd` đúng một lần
với lý do `close`. Nếu session đang xử lý, hãy chờ `session.whenIdle()` rồi mới đóng.
Với session của thành viên trong team, hãy dùng `team.close()`. Các lời gọi
`agent.generate()` và `agent.stream()` vẫn tự đóng session dùng cho từng lượt.

## Mới: hook chạy ngoài tiến trình

`@alvin0/ai-agent-sdk-hooks-node` chạy hook handler dưới dạng lệnh hoặc HTTP
endpoint theo wire protocol hook của Claude Code, và đọc khối `hooks` trong các
file settings kiểu Claude Code.

```ts
import { commandHook, loadHooksSettings } from '@alvin0/ai-agent-sdk-hooks-node'

const session = agent.createSession({
  registry,
  lifecycleHooks: [
    loadHooksSettings({ files: ['.claude/settings.json'] }),
    { PreToolUse: [{ matcher: 'shell', handler: commandHook<'PreToolUse'>({ command: 'node', args: ['scripts/guard.mjs'] }) }] },
  ],
})
```

Lệnh thoát với mã 2 sẽ chặn hành động, lấy stderr làm lý do; mọi mã thoát khác 0
còn lại được coi là handler lỗi. Xem
[README của package](https://github.com/alvin0/ai-agent-sdk/blob/main/packages/hooks-node/README.md)
để biết đầy đủ protocol.

## Mới: code mode (thử nghiệm)

Code mode cho phép model viết một chương trình ngắn gọi các tool được cấp quyền
dưới dạng `tools.name(args)` thay vì mỗi vòng model chỉ gọi một tool. Tính năng
này đang thử nghiệm và tắt theo mặc định: cung cấp executor một lần trong cấu hình
runtime, rồi bật cho từng agent hoặc session bằng `experimentalCodeMode`.

```ts
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runtime = await createAgentRuntime({
  providers, experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
})
const agent = runtime.agent({
  id: 'analyst', model, instructions, tools: [listRows, listOwners],
  experimentalCodeMode: { allow: ['list_rows', 'list_owners'] },
})
```

Lời
gọi child vẫn đi qua đủ các bước policy, approval và interceptor như lời gọi
trực tiếp, và thời gian chờ approval hay user input không bị tính vào deadline
của chương trình. Xem [Code Mode](/vi/12-experimental/code-mode).

## Sửa lỗi Windows trong observation journal của Node

Không cần thao tác gì. Journal của Node giờ ghi segment theo offset tường minh,
nên một lần ghi lỗi có thể được rollback trên Windows. Khi thay cursor của
journal, SDK thử lại trong thời gian ngắn nếu antivirus hoặc search indexer đang
giữ file, thay vì thất bại với `EPERM`.

## Kiểm tra sau khi nâng cấp

1. Cài mọi package `@alvin0/ai-agent-sdk-*` ở `0.1.19`; không hỗ trợ trộn
   version.
2. Xác nhận `SDK_VERSION` từ `@alvin0/ai-agent-sdk-core` trả về `0.1.19`.
3. Nếu dùng program grant, tìm các giá trị `toolChoice` ép buộc và các grant nêu
   tên native tool (xem ở trên).
4. Chạy bộ test của bạn. Kiểm tra cục bộ không chứng minh việc publish lên npm
   hay CI trên hạ tầng hosted đã thành công.

## Xem thêm

- [Lifecycle Hooks](/vi/02-agents/hooks)
- [Code Mode](/vi/12-experimental/code-mode)
- [Vòng đời agent](/vi/02-agents/lifecycle)
- [Observability](/vi/10-advanced/observability)
- [Nâng cấp lên 0.1.14](/vi/01-introduction/upgrading-to-0-1-14)
