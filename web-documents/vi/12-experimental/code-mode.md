# Code Mode

**Thử nghiệm.** Code mode mới có từ **0.1.19**, tắt theo mặc định, và tên cũng
như hành vi có thể thay đổi ở bất kỳ bản phát hành nào.

Ở code mode, model viết một chương trình JavaScript ngắn thay vì mỗi vòng model
chỉ gọi một tool. Chương trình gọi các tool bạn cấp grant dưới dạng
`tools.name(args)`, lọc, join hoặc đếm kết quả, rồi chỉ trả về câu trả lời. Chỉ
kết quả của chương trình đi vào context của model.

Code mode xây trên [program tool](/vi/12-experimental/programmatic-tools): code
tool là một program, và mọi lời gọi nó tạo ra đều đi qua scheduler như lời gọi
trực tiếp.

## Khi nào nên bật

Bật code mode theo từng agent, và chỉ cho công việc cần phân trang, lọc, join
hoặc tổng hợp nhiều kết quả tool. Với tác vụ nhỏ, nó tốn nhiều token hơn gọi tool
trực tiếp.

Số liệu dưới đây đến từ một cấu hình model live (`gpt-6-luna`, effort medium),
đo theo các gate đăng ký trước. Số token là input chưa cache cộng output trên mỗi
task đúng.

| Khối lượng công việc | Kết quả so với khi tắt code mode | Khuyến nghị |
| --- | --- | --- |
| Lọc, join, phân trang, nhiều nguồn (S1) | Đúng 74% → 100%; token −79% (`code-only`), −77% (`both`); độ trễ p95 −39% | Bật với `code-only` |
| Tra cứu đơn lẻ (S2) | Độ đúng như nhau; token +18% (`code-only`), +52% (`both`) | Để tắt |
| 48 tool MCP sau một grant (S3-MCP) | Độ đúng như nhau; token chưa cache +86%, token kể cả input đã cache −44%; so với `both`, −24% (gate yêu cầu −30%) | Chỉ bật khi không có prompt caching hoặc catalog lớn |
| Tác vụ nhỏ hỗn hợp, held-out (S3, 26 nhóm) | Độ đúng như nhau (0 pp, CI −3.9 đến +4.6 pp); token +28%; độ trễ p50 +345 ms | Bật theo từng agent, không bật toàn cục |
| An toàn khi ghi (S4) | 0 tác động trái phép trong 18 lượt | Giữ policy chặn lệnh ghi từ code |
| Tra cứu tuần tự (S5) | Độ trễ p50 +20% | Child vẫn chạy lần lượt từng cái |

Dòng S3-MCP cần đọc kỹ. Giấu một catalog lớn sau một code tool nghĩa là model
không còn nhận mọi schema tool ở mỗi vòng. Phần tiết kiệm đó chỉ thấy được khi
input đã cache bị tính tiền như input khác. Khi nhà cung cấp cache prompt, chi phí
chưa cache lại tăng.

Giới hạn của bằng chứng này: một cấu hình model, cohort phát triển mà tác giả đã
thấy, không quy đổi ra tiền, và prompt caching tuỳ nhà cung cấp. Hãy đo khối
lượng công việc của bạn trước khi bật code mode rộng rãi. Báo cáo:
[development](https://github.com/alvin0/ai-agent-sdk/blob/main/docs/evaluations/code-mode-development-2026-12-03/report.md)
và
[held-out](https://github.com/alvin0/ai-agent-sdk/blob/main/docs/evaluations/code-mode-held-out-2026-12-03/report.md).

## Cài đặt

```bash
pnpm add @alvin0/ai-agent-sdk-core @alvin0/ai-agent-sdk-code-mode @alvin0/ai-agent-sdk-code-mode-quickjs
```

| Package | Runtime | Nội dung |
| --- | --- | --- |
| `@alvin0/ai-agent-sdk-code-mode` | Universal | `codeMode`, `createCodeModeTool`, hợp đồng `CodeModeExecutor`, `renderCodeModeTypes`, `experimentalMcpCodeTools`. Package này không bao giờ tự chạy code. |
| `@alvin0/ai-agent-sdk-code-mode-quickjs` | Node 22.18+ | `createQuickJsCodeExecutor`, chạy code trong guest QuickJS/WASM bên trong một worker thread của Node |

## Cấu hình theo từng agent

Cấp cho runtime một executor dùng chung, cho từng agent opt-in, rồi thu hẹp grant
theo session:

```ts
import { createAgentRuntime } from '@alvin0/ai-agent-sdk-core'
import { codeMode } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runtime = await createAgentRuntime({
  providers,
  experimentalCodeMode: codeMode({ executor: createQuickJsCodeExecutor() }),
})

const agent = runtime.agent({
  id: 'analyst', model, instructions,
  tools: [listRows, listOwners],
  experimentalCodeMode: { allow: ['list_rows', 'list_owners'], maxCalls: 50 },
})

const session = agent.createSession({
  experimentalCodeMode: { allow: ['list_rows'], maxCalls: 10 },
})
```

Option ở runtime chỉ cung cấp executor. Chưa agent nào dùng code mode cho tới khi
agent đó đặt `experimentalCodeMode` là `true` hoặc một object.

| Cấp | Option | Nhận gì |
| --- | --- | --- |
| Runtime | `experimentalCodeMode: codeMode({ executor, limits?, prelude?, types? })` | Executor dùng chung và giới hạn mặc định |
| Agent | `experimentalCodeMode: true \| { allow?, maxCalls?, exposure?, limits?, toolName?, provider? }` | Opt-in. `provider` thay executor của runtime cho riêng agent này. `toolName` mặc định là `run_code`. |
| Session | `experimentalCodeMode: false \| { allow?, maxCalls?, exposure?, limits? }` | Thu hẹp grant của agent, hoặc `false` để tắt code mode |

Session chỉ được thu hẹp. Mỗi trường hợp sau ném `TypeError` khi tạo session:

- nêu tên tool hoặc source mà agent không cấp grant;
- `maxCalls` lớn hơn của agent (trần mặc định là 1.000);
- giới hạn lớn hơn của agent, hoặc key giới hạn không xác định;
- `exposure: 'both'` khi agent dùng `code-only`;
- bật code mode cho agent chưa opt-in.

Nếu agent opt-in mà cả runtime lẫn agent đều không cung cấp executor,
`runtime.agent()` ném `TypeError` có code `CODE_MODE_EXECUTOR_MISSING`. Một tool
đã có sẵn trùng tên code tool (`run_code` hoặc `toolName` của bạn) cũng ném
`TypeError`.

`experimentalCodeMode: false` trên session được resume sẽ khôi phục danh sách tool
bình thường và thu hồi các khai báo code đã gửi trước đó.

## Grant

`allow` liệt kê những gì chương trình được gọi. Có thể trộn tên tool cụ thể với
selector theo tool source:

```ts
const ops = runtime.agent({
  id: 'ops', model, instructions,
  toolSources: [github],
  experimentalCodeMode: { allow: ['list_owners', { source: github.id }], exposure: 'code-only' },
})
```

- **Grant mặc định.** Khi không có `allow`, grant gồm các tool của chính agent và
  session cùng tool source của chúng. Tool của skill và của team vẫn để model gọi.
- **Selector.** `{ source: id }` cấp grant cho mọi tool mà source đó đang công bố.
  Mỗi lần chạy chương trình chụp lại danh sách tên, nên tool mà source thêm sau
  sẽ có ở lần chạy kế tiếp.
- **Kích thước.** Mỗi `allow` bạn viết nhận tối đa 64 mục. Chương trình từ chối
  chạy với `PROGRAM_GRANT_TOO_LARGE` khi hơn 256 tool đang tồn tại được resolve.
  Tên không tồn tại không chiếm chỗ.
- **Tên dành riêng.** `submit_result` và `request_user_input` là control tool của
  SDK. Nêu `submit_result` trong `allow` sẽ ném `TypeError`; model luôn tự nộp kết
  quả trực tiếp. Grant có thể nêu rõ `request_user_input`.
- **Native tool** (do nhà cung cấp host) vẫn để model gọi. Nêu một native tool đã
  cấu hình trong `allow` sẽ ném `TypeError`.
- **Role trong team.** Role bị giới hạn của managed team chỉ dùng code mode khi
  danh sách `tools` của role nêu tên code tool.

### Exposure

| `exposure` | Tool được grant trong danh sách tool của model | Dùng khi |
| --- | --- | --- |
| `code-only` (mặc định với `experimentalCodeMode`) | Bị ẩn; chỉ gọi được qua chương trình | Phần lớn khối lượng công việc code mode. Nó tốn ít token hơn `both` ở mọi suite đo cả hai. |
| `both` | Vẫn được liệt kê; model gọi trực tiếp hoặc từ code đều được | Bạn muốn gọi một tool từ code mà vẫn giữ lời gọi trực tiếp, ví dụ một lệnh ghi bị interceptor chặn khi gọi từ code |

Thu hẹp grant ở session không làm lộ tool: mọi tool mà agent đánh dấu `code-only`
vẫn bị ẩn khỏi lời gọi trực tiếp, kể cả tool được chọn theo source. Một
`toolChoice` ép buộc nêu tên tool bị ẩn sẽ ném `TypeError` trước request tới model.

## Model nhìn thấy gì

Model thấy một tool, mặc định là `run_code`, nhận `{ code }`. Mô tả của tool dặn
model lấy mẫu trước khi chưa rõ hình dạng output, lọc và đếm ngay trong chương
trình, và chỉ trả về câu trả lời cuối.

Mỗi vòng model cũng mang theo khai báo TypeScript cho grant hiệu lực, được tính
lại ở mọi vòng để theo kịp thay đổi của tool source:

```ts
declare const tools: {
  /** List rows for a table. */
  list_rows(input: { table: string; cursor?: string }): Promise<{ rows: Array<unknown>; next?: string }>;
  /** Find the owner of a row. */
  list_owners(input: { ids: Array<string> }): Promise<unknown>; /* output shape unknown: inspect a sample first */
};
```

- **Kiểu output** lấy từ `experimentalOutputSchema` của tool. Không có schema thì
  kiểu trả về là `unknown` và khai báo nhắc model xem một mẫu trước.
- **Cú pháp gọi theo executor.** Executor async mặc định khai báo `Promise<T>` và
  model viết `await tools.list_rows(args)`. Executor đồng bộ (`mode: 'sync'`)
  khai báo `T` và model viết `tools.list_rows(args)`. Tên không phải identifier
  dùng ngoặc vuông: `tools['search-issue'](args)`.
- **Kích thước.** Khai báo bị giới hạn 24 KiB. Tool không vừa được nêu tên trong
  comment `Omitted`; chương trình vẫn đọc được schema của chúng từ `TOOLS`. Truyền
  `types: false` cho `codeMode()` hoặc `createCodeModeTool()` để không gửi khai
  báo.

Trong guest QuickJS, chương trình còn dùng được:

| Tên | Tác dụng |
| --- | --- |
| `tools.name(args)` | Gọi một tool được grant và trả về giá trị, hoặc ném lỗi |
| `callTool(name, args)` | Như trên, cho tên nằm trong biến |
| `callToolResult(name, args, { retain: true })` | Trả thêm `schema` (`validated` hoặc `unchecked`) và một `handle` |
| `loadResult(handle)` | Đọc lại giá trị đã giữ ở một lần chạy sau trong cùng lượt |
| `TOOLS` | Các tool được grant cùng tham số và hợp đồng output |
| `console.log`, `info`, `warn`, `error` | Được thu vào `logs` |

Chương trình có thể là thân hàm kết thúc bằng `return`, một khối JavaScript có
fence, một arrow `async () => { ... }` đứng riêng, hoặc một biểu thức cuối. Child
chạy lần lượt từng cái, kể cả khi dùng `Promise.all`.

## Giới hạn

| Giới hạn | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `wallMs` | 60.000 | Thời gian thực cho một lần chạy, gồm cả thời gian chạy child, không tính thời gian chờ approval và user input. Tối đa 2.147.483.647 ms |
| `cpuMs` | 5.000 | Thời gian CPU của guest. Thời gian chờ host không tính. Tối đa 2.147.483.647 ms |
| `memoryBytes` | 16 MiB | Heap của guest; không phải giới hạn cho toàn tiến trình |
| `maxSourceBytes` | 32 KiB | Mã nguồn chương trình lớn nhất được nhận |
| `maxLogBytes` | 16 KiB | Tổng output console được giữ; một mục rỗng tốn một byte |
| `maxResultBytes` | 16 KiB | Kết quả JSON lớn nhất trả về model |

Đặt giới hạn ở `codeMode({ limits })`, ở agent, hoặc hẹp hơn ở session. Giới hạn
bỏ trống lấy giá trị mặc định. Mọi giới hạn phải là số nguyên dương an toàn; giá
trị không hợp lệ sẽ ném lỗi khi tạo tool. `wallMs` và `cpuMs` lớn hơn
2.147.483.647 ms bị từ chối vì sẽ tràn timer.

Executor QuickJS có thêm option riêng:

| Option | Mặc định | Ý nghĩa |
| --- | --- | --- |
| `mode` | `'async'` | `'sync'` khiến lời gọi trả giá trị trực tiếp; khi đó `await` ở cấp cao nhất bị từ chối với `PROGRAM_ASYNC_UNSUPPORTED` |
| `quickjsEntry` | `quickjs-emscripten` đi kèm | Đường dẫn hoặc URL `file:` tới một entry ESM QuickJS khác |
| `workerHeapMb` | 64 | Trần V8 old-generation cho worker thread |
| `maxReplyBytes` | 256 KiB | Kết quả tool lớn nhất được đưa vào guest |
| `observer` | không có | Chẩn đoán `workerStarted` và `workerExited` |

### Thời gian chờ người không bị tính

Khi một child call chờ approval hoặc chờ câu trả lời cho `request_user_input`,
đồng hồ thực tạm dừng. Thời gian chờ không tính vào deadline của lượt, của
executor và của chương trình. Với tool tuỳ biến chờ người
(`awaitsPerson: true`), chỉ phần thân `execute` của nó được loại trừ. Cancellation
vẫn có hiệu lực trong lúc chờ. Deadline tool của chính code tool (`timeoutMs`
hoặc `maxToolDurationMs` của runtime) vẫn áp dụng cho phần còn lại của lần chạy
và báo `TOOL_TIMEOUT`.

## Child call vẫn theo policy của host

Mọi lời gọi từ code đều đi qua đủ các bước admission, policy, approval,
checkpoint, interceptor và post-policy như lời gọi trực tiếp. Child call:

- tiêu vào ngân sách `maxToolCalls` của lượt, và `maxCalls` giới hạn chúng theo
  mỗi lần chạy;
- không bao giờ vào history mà model nhìn thấy;
- mang `parentCallId`, tức code call bên ngoài, trên context mà interceptor và
  checkpoint nhận.

Để chặn một tool có thay đổi dữ liệu khi gọi từ code, hãy deny nó trong
interceptor khi có `parentCallId`:

```ts
const session = agent.createSession({
  interceptors: [{
    name: 'no-writes-from-code',
    async before(call, next) {
      if (call.toolName === 'write_file' && call.parentCallId) {
        return { kind: 'deny', reason: 'Direct writes only' }
      }
      return next()
    },
  }],
})
```

Với `code-only`, tool bị deny trong code sẽ hoàn toàn không gọi được. Nên để các
tool thay đổi dữ liệu ra ngoài `allow`. Nếu cần cấp grant trong code mà vẫn giữ lời
gọi trực tiếp, hãy dùng `exposure: 'both'`.

Khi một child được grant kết thúc lượt, chương trình vẫn có thể xử lý xong kết
quả của nó. Kết quả của chương trình bên ngoài được ghi vào history và lượt kết
thúc trước request tiếp theo tới model.

## Kết quả, log và usage

Một lần chạy thành công trả về:

```json
{
  "result": { "overdue": 3 },
  "toolsUsed": [{ "name": "list_rows", "calls": 4, "failed": 0 }],
  "logs": ["page 1: 50 rows"]
}
```

- `toolsUsed` đếm số lời gọi và số lần thất bại cho tối đa 126 tên được grant khác
  nhau. Các tên được grant còn lại được gộp vào một dòng có
  `bucket: "other-granted"`; lời gọi tới tool ngoài grant vào
  `bucket: "not-granted"`.
- `logs` có mặt khi chương trình có log. Khi log vượt `maxLogBytes`,
  `logsDropped` báo số mục và số byte UTF-8 bị bỏ. Log phát ra trước lỗi vẫn được
  giữ; output dừng khi bắt đầu mã hoá kết quả.
- Response đã render đi qua ngân sách output tool thông thường và spill store
  `read_tool_output`.

Chương trình thất bại là một tool call thất bại có `code` lỗi. Theo sau message
là một dòng JSON với `toolsUsed` và `logs` nếu có, để model sửa chương trình:

```text
code:    PROGRAM_FAILED
message: <error message>
         {"toolsUsed":[{"name":"list_rows","calls":1,"failed":0}],"logs":["ok"]}
```

### Mã lỗi

| Code | Ý nghĩa |
| --- | --- |
| `CODE_MODE_EXECUTOR_MISSING` | Do `runtime.agent()` ném: agent đã opt-in nhưng không có executor |
| `EXECUTOR_UNAVAILABLE` | Thiếu entry QuickJS. Không có gì được chạy |
| `EXECUTOR_FAILED` | Executor ném lỗi hoặc worker gặp lỗi. Message của lỗi ném ra được giấu khỏi model |
| `EXECUTOR_EXITED` | Worker thoát giữa chừng |
| `INVALID_EXECUTOR_CONFIG` | Lời gọi executor trực tiếp nhận giới hạn không hợp lệ |
| `PROGRAM_NOT_GRANTED` | Code tool chạy mà không có program grant |
| `PROGRAM_GRANT_TOO_LARGE` | Hơn 256 tool đang tồn tại được resolve |
| `PROGRAM_DEADLINE` | Lần chạy vượt `wallMs` |
| `PROGRAM_FAILED` | Chương trình ném lỗi, kể cả khi vượt `cpuMs` hoặc không bắt một child call thất bại |
| `PROGRAM_NO_RESULT` | Chương trình không trả về gì |
| `PROGRAM_RESULT_TOO_LARGE`, `PROGRAM_PROJECTION_TOO_LARGE` | Kết quả vượt `maxResultBytes` |
| `NON_JSON_VALUE` | Kết quả không phải JSON không mất mát |
| `PROGRAM_PENDING` | Chương trình await một promise không bao giờ settle |
| `PROGRAM_ASYNC_UNSUPPORTED`, `PROGRAM_MODULES_UNSUPPORTED` | `await` ở cấp cao nhất trong sync mode, hoặc `import`/`require` |
| `PRELUDE_FAILED` | `prelude` của host thất bại |
| `TOOL_ABORTED` | Lượt bị huỷ |
| `TOOL_TIMEOUT` | Deadline tool của chính code tool hết hạn |

Bên trong chương trình, một child call thất bại sẽ ném lỗi có message bắt đầu
bằng code của nó, ví dụ `PROGRAM_TOOL_NOT_ALLOWED` (không được grant),
`PROGRAM_CALL_CAP` (vượt `maxCalls`), `PROGRAM_REPLY_TOO_LARGE` (vượt
`maxReplyBytes`), `PROGRAM_INVALID_ARGUMENTS`, hoặc một lỗi tool như
`TOOL_DENIED`. Chương trình có thể bắt lỗi này; nếu không, lần chạy thất bại với
`PROGRAM_FAILED`.

## Các kiểu thất bại

- **Thiếu executor thì đóng an toàn (fail closed).** Agent opt-in mà không có
  executor sẽ thất bại ngay ở `runtime.agent()`. Thiếu entry QuickJS khiến mỗi lần
  chạy thất bại với `EXECUTOR_UNAVAILABLE`. Executor không bao giờ quay sang chạy
  code trên host.
- **Grant cố định theo từng lần chạy.** Chương trình thấy các tool đã resolve lúc
  nó bắt đầu. Sau khi một tool source ngắt kết nối, các chương trình sau không còn
  thấy tool của nó, và lời gọi tới chúng thất bại với `PROGRAM_TOOL_NOT_ALLOWED`.
- **Program không gọi được program.** Grant nêu tên một program tool khác, kể cả
  chính nó, sẽ ném lỗi khi tạo session.
- **Handle đã giữ hết hạn cùng lượt.** `callToolResult(..., { retain: true })` có
  thể báo `retainRefused` thay vì trả handle khi store từ chối giá trị.

## Seam cấp thấp

Để tự đăng ký code tool, tạo nó bằng `createCodeModeTool` và cấp grant qua
`experimentalPrograms`. Seam này mặc định `exposure: 'both'`:

```ts
import { createCodeModeTool } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

const runCode = createCodeModeTool({
  executor: createQuickJsCodeExecutor(),
  limits: { wallMs: 20_000 },
})
const agent = runtime.agent({ id: 'analyst', model, instructions, tools: [runCode, listRows, listOwners] })
const session = agent.createSession({
  experimentalPrograms: [{ tool: 'run_code', allow: ['list_rows', 'list_owners'], maxCalls: 20, exposure: 'code-only' }],
})
```

Với một code tool, chỉ dùng seam này hoặc `experimentalCodeMode`, không dùng cả
hai: grant ở session nêu tên code tool đã cấu hình của agent sẽ ném `TypeError`.

Để chạy code ở nơi khác QuickJS, hãy hiện thực `CodeModeExecutor` (`id`,
`callStyle` tuỳ chọn, `execute(request, bridge)`, `close()` tuỳ chọn). Executor
phải fail closed với lỗi như `EXECUTOR_UNAVAILABLE`, không cho guest lối ra nào
ngoài `bridge.call` và `bridge.load`, cưỡng chế `request.limits`, dừng khi
`request.signal` abort, và trả lỗi dạng `{ code, message }` không kèm stack trace.
`normalizeCode(source, mode)` biến code có fence, arrow và biểu thức cuối thành
thân hàm cho một guest JavaScript.

## Công bố một MCP tool `code`

`experimentalMcpCodeTools` trả về catalog chỉ có một tool, mặc định tên `code`,
để đưa vào `createMcpServer`. Client MCP gọi tool cục bộ của bạn và tool MCP thượng
nguồn đã kết nối thông qua nó:

```ts
import { experimentalMcpCodeTools } from '@alvin0/ai-agent-sdk-code-mode'
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'
import { createMcpServer } from '@alvin0/ai-agent-sdk-mcp-server'

const tools = experimentalMcpCodeTools({
  executor: createQuickJsCodeExecutor(),
  tools: [listOwners],
  toolSources: [github],
  allow: ['list_owners', { source: github.id }],
  maxCalls: 10,
})
const server = createMcpServer({ id: 'analytics', tools })
```

- Kết nối các client MCP thượng nguồn trước khi công bố. Host sở hữu vòng đời của
  chúng và của executor.
- Mô tả và input schema của tool mang khai báo TypeScript của grant. Toàn bộ mô tả
  nằm trong 16 KiB và nêu tên tool bị lược khi còn chỗ. `description` tuỳ biến
  vượt 16 KiB sẽ ném `TypeError`.
- Client gửi `{ "code": "return await tools.list_owners({})" }` và nhận
  `{ result }`. Log và usage không được trả về. Lỗi dùng `isError` của MCP cùng
  `structuredContent.error`; exception nội bộ được che đi.
- Mỗi request HTTP chụp một snapshot của các source đã cấu hình, dùng cho cả liệt
  kê lẫn thực thi, và có call cap cùng kết quả đã giữ riêng.
- Đặt `limits` để giới hạn executor. Cung cấp policy của host qua `interceptors`
  và `checkpoint` tuỳ chọn. Yêu cầu approval bị từ chối trừ khi bạn truyền broker
  `approvals` cho kênh approval của riêng bạn; client MCP không thể approve một
  child call.

Phục vụ nó như mọi MCP server khác; xem [MCP Server](/vi/07-mcp/mcp-server).

## Ghi chú bảo mật

- **Chỉ tool được grant mới gọi được.** Model không thể nới grant, và session chỉ
  có thể thu hẹp grant của agent. Lời gọi ngoài grant thất bại với
  `PROGRAM_TOOL_NOT_ALLOWED`.
- **Guest được cô lập.** QuickJS chạy dạng WASM, không có quyền truy cập
  filesystem, mạng, biến môi trường hay module. Lối ra duy nhất là bridge tới
  scheduler. Một interrupt của QuickJS cưỡng chế thời gian CPU của guest và heap
  của guest bị giới hạn.
- **Bản thân worker không phải ranh giới bảo mật.** Mỗi lần chạy có một worker
  thread Node mới, khởi động với `env` rỗng và heap V8 bị giới hạn, rồi bị dừng
  khi lần chạy kết thúc. Đó là code host thông thường. Với workload không tin cậy
  có dữ liệu nhạy cảm, hãy chạy host trong container hoặc VM.
- **`prelude` không có thêm quyền.** Code helper của host chạy trong guest trước
  chương trình và chỉ gọi được tool qua cùng bridge đó.

## Đọc tiếp

- [Program tool](/vi/12-experimental/programmatic-tools) — grant và nested tool port
- [Permissions](/vi/03-tools/permissions) — interceptor và approval
- [MCP Server](/vi/07-mcp/mcp-server) — host tool `code`
- [Experimental](/vi/12-experimental/) — các phần tạm thời khác
