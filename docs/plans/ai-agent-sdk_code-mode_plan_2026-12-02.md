# Code mode — plan chi tiết

**Ngày:** 02/12/2026\
**Trạng thái:** D1–D5 **đã duyệt ngày 02/12/2026** theo [§10.2](#102-đề-xuất-chốt). Mặc định của D3 là `'code-only'` theo spike D ([§10.5](#105-spike-d-code-only-trên-4-tool)). CM-1 đang làm trên branch `feat/code-mode`.\
**Nền:** [PTC quick plan](ai-agent-sdk_ptc_quick-plan_2026-09-27.md), [Hermes/OpenClaw implementation plan](ai-agent-sdk_hermes_openclaw_implementation-plan_2026-09-26.md), [sample programmatic-tools](../../samples/programmatic-tools/README.md).\
**Tham khảo ngoài:** [Cloudflare `@cloudflare/codemode`](https://github.com/cloudflare/agents/tree/main/packages/codemode), [Claude Code — Code Mode](https://code.claude.com/docs/en/code-mode).\
**Nguyên tắc giữ nguyên:** SDK cung cấp seam, host giữ quyền. Code mode mặc định tắt. Mỗi child call vẫn đi qua admission, policy, approval, checkpoint, interceptor như call thường. Không fallback sang chạy code trên host.

---

## 1. Code mode là gì, và SDK đang ở đâu

Thay vì model gọi từng tool rồi đọc từng kết quả, model viết **một đoạn JavaScript** gọi nhiều tool, lọc/gộp dữ liệu trong sandbox, và chỉ kết quả cuối quay lại context.

| Thành phần | Cloudflare codemode | Claude Code Code Mode | SDK hiện tại (PTC) |
|---|---|---|---|
| Tool chạy code | `codemode` (`{ code }`) | `REPL` (`{ code }`) | `execute_program` (sample) |
| Cách model thấy tool | Khai báo TypeScript sinh từ schema, namespace `codemode.x()` | Helper (`$`, `edit`) + tool gốc | JSON `TOOLS` + `callTool('name', args)` |
| Dạng code | async arrow function | Giá trị biểu thức cuối | Function body kết thúc bằng `return` |
| Sandbox | Dynamic Worker (Worker Loader), chặn mạng | Không sandbox JS; shell theo Bash sandbox | QuickJS/WASM trong Node worker, `env: {}` |
| Quyền mỗi child call | Legacy: loại tool `needsApproval`; runtime mới: pause + replay | Prompt/rule theo tên tool gốc | Full pipeline (pre-policy, approval, interceptor, post-policy) |
| Kết quả trả model | `{ result, error, logs }` | `result, stdout, stderr, toolsUsed`, output dài → file | Chỉ `result` |
| Timeout | 60 s | 10 phút (không tính thời gian chờ prompt) | `wallMs` 20 s (tính cả approval — cần kiểm) |
| Song song | Có | Có | `Promise.all` được nhưng child chạy tuần tự (Q4 hoãn) |
| Cấu hình | Theo tool instance | Biến môi trường + `tools: REPL` cho subagent | Chỉ `experimentalPrograms` ở **session** |

Đã có và giữ: `experimentalPrograms`, `experimentalNestedToolPort`, `experimentalOutputSchema`, `ToolCallContext.parentCallId`, handle store theo turn, conformance A01–A15 (sync 13/13, async 14/14), MCP `outputSchema` → `experimentalOutputSchema` ([tool-bridge.ts](../../packages/mcp/src/client/tool-bridge.ts)).

Evidence cũ cần nhớ khi thiết kế: trên FILTER/JOIN, PTC 24/24 so với 14/24, token median −77%. Bật cho mọi task: +26% token, +9% p95 latency; model yếu (ZenMux) giảm 4pp chất lượng. **Vì vậy code mode phải bật theo agent/workload, không bật toàn cục.**

---

## 2. Mục tiêu và ngoài phạm vi

**Mục tiêu**

1. Người dùng SDK bật code mode bằng cấu hình, không phải copy sample.
2. Một cấu hình chung (executor, limit) dùng lại cho nhiều agent; mỗi agent tự quyết có bật hay không và được gọi tool nào.
3. Model nhìn thấy tool dưới dạng TypeScript có type, kết quả có `logs` và `toolsUsed`.
4. Benchmark bật/tắt lặp lại được, báo cáo đọc hiểu ngay: "bật cho loại việc nào, lợi bao nhiêu, mất bao nhiêu".

**Ngoài phạm vi (giữ quyết định cũ)**

- Durable continuation / resume program sau khi turn kết thúc (Q3 cũ): vẫn là việc của host.
- Chạy JS trực tiếp trên host không sandbox (kiểu Claude Code). SDK chỉ chấp nhận executor cô lập.
- Helper coding-agent (`$`, `edit`) trong core. Host tự cung cấp qua `prelude` (xem CM-4).
- Tính chi phí bằng USD. Chỉ báo token.

---

## 3. Quyết định cần chốt

| ID | Câu hỏi | Đề xuất | Lý do |
|---|---|---|---|
| D1 | Executor là sample hay package? | **Package mới** `@alvin0/ai-agent-sdk-code-mode` (interface, sinh type, chuẩn hoá code; không phụ thuộc Node) + `@alvin0/ai-agent-sdk-code-mode-quickjs` (executor Node, `quickjs-emscripten` là peer dependency pin version). | Quyết định 27/09 "sample, không package" phù hợp lúc đó vì chưa có consumer. Yêu cầu mới là "người dùng bật bằng config", nên cần package. Core chỉ nhận interface, không phụ thuộc QuickJS. |
| D2 | Cấu hình chung hay riêng từng agent? | **Cả hai, phân tầng:** runtime giữ hạ tầng (executor, limit mặc định) nhưng **không bật cho agent nào**; agent definition bật và khai tool được gọi; session chỉ được tắt hoặc thu hẹp. Chi tiết §4. | Evidence cho thấy bật toàn cục làm tăng token và hại model yếu. Hạ tầng thì nên khai một lần. |
| D3 | Tool gốc còn hiện cho model khi bật code mode? | Option `exposure: 'both' \| 'code-only'`, mặc định `'both'` (đã đổi thành `'code-only'` sau spike, §10.5). | `'both'` an toàn với task nhỏ (model gọi thẳng). `'code-only'` bỏ schema tool gốc khỏi request, lợi lớn khi nhiều MCP tool. Quyết định mặc định cuối theo benchmark (§6). |
| D4 | Dạng code chấp nhận | Nhận cả ba: function body có `return`, async arrow function, giá trị biểu thức cuối; tự bỏ code fence. | Giảm lỗi cú pháp của model; tương thích cả hai kiểu tham khảo. |
| D5 | Mở lại Q4 (child song song)? | **Chưa.** Chỉ mở nếu suite S5 (§6) cho thấy tuần tự là nút cổ chai latency. | Song song bắt buộc khoá lại semantics admission, budget, checkpoint order. Chưa có evidence cần. |

---

## 4. Thiết kế cấu hình (trả lời D2)

### 4.1 Ba tầng

| Tầng | Field | Chứa gì | Không được làm |
|---|---|---|---|
| Runtime (chung) | `createAgentRuntime({ experimentalCodeMode })` | `executor`, `limits` mặc định, `output` (giới hạn log/result) | Bật code mode cho agent nào |
| Agent definition | `runtime.agent({ experimentalCodeMode })` | Bật (`true` hoặc object), `allow`, `maxCalls`, `exposure`, `toolName`, override `limits`/`executor` | — |
| Session | `agent.createSession({ experimentalCodeMode })` | `false` để tắt; hoặc object chỉ **thu hẹp** (`allow` ⊆, `maxCalls` ≤, `limits` ≤) | Mở rộng quyền; bật khi agent không bật |

Thứ tự áp dụng: runtime → agent → session. Session mở rộng quyền thì throw `TypeError` khi tạo session (fail sớm, cùng kiểu `captureProgramGrants`).

### 4.2 Ví dụ

```ts
import { createQuickJsCodeExecutor } from '@alvin0/ai-agent-sdk-code-mode-quickjs'

// 1. Hạ tầng dùng chung. Chưa agent nào có code mode.
const runtime = createAgentRuntime({
  providers,
  experimentalCodeMode: {
    executor: createQuickJsCodeExecutor({ quickjsEntry }),
    limits: { wallMs: 60_000, cpuMs: 5_000, heapBytes: 16 * 1024 * 1024 },
    output: { maxLogBytes: 16 * 1024 },
  },
})

// 2. Agent phân tích dữ liệu: bật, chỉ gọi tool đọc.
const analyst = runtime.agent({
  id: 'analyst', model, instructions,
  tools: [listRows, listOwners, updateRow],
  experimentalCodeMode: { allow: ['list_rows', 'list_owners'], maxCalls: 50 },
})

// 3. Agent chat thường: không khai gì → tắt.
const helper = runtime.agent({ id: 'helper', model, instructions, tools: [search] })

// 4. Agent MCP nặng: chỉ thấy tool code, gọi mọi tool của một MCP server.
const ops = runtime.agent({
  id: 'ops', model, instructions, toolSources: [githubMcp],
  experimentalCodeMode: { allow: [{ source: 'github' }], exposure: 'code-only' },
})

// 5. Session: tắt cho request này, hoặc thu hẹp.
analyst.createSession({ experimentalCodeMode: false })
analyst.createSession({ experimentalCodeMode: { allow: ['list_rows'], maxCalls: 10 } })
```

### 4.3 Quy tắc

- **Không executor thì fail closed.** Agent bật code mode mà runtime và agent đều không có executor: throw `CODE_MODE_EXECUTOR_MISSING` khi tạo agent, không âm thầm tắt.
- **`experimentalCodeMode` biên dịch xuống `experimentalPrograms`.** Code mode tạo một program tool (mặc định tên `run_code`) và một grant. Seam cũ giữ nguyên cho host cần nhiều program tool. Khai cùng tên tool ở cả hai nơi: throw.
- **Team / subagent.** Worker kế thừa cấu hình của definition worker. Role bị giới hạn tool (`restricted`) vẫn tắt như hiện nay ([managed-spawn.ts:291](../../packages/core/src/agent/team/managed-spawn.ts#L291)), trừ khi role liệt kê tên tool code, giống cách Claude Code yêu cầu thêm `REPL` vào `tools` của subagent.
- **Selector trong `allow`.** Tên chính xác, hoặc `{ source: '<toolSource id>' }`. Selector được resolve thành danh sách tên **khi program bắt đầu** (snapshot); tool đổi giữa chừng vẫn trả `PROGRAM_STALE_CATALOG`. Giới hạn 64 tên mỗi grant được xem lại ở CM-7 vì một MCP server có thể vượt.
- **Mutation.** Code mode không tạo quyền. Muốn chặn tool ghi trong code: interceptor `before` kiểm `parentCallId`, như README sample đã ghi. Benchmark S4 kiểm điều này.

---

## 5. Hạng mục triển khai

Mỗi hạng mục: thay đổi, vị trí, acceptance. Thay đổi public surface phải regenerate fixture surface sau review.

### CM-1 — Interface executor và package (D1)

- `CodeModeExecutor` trong `packages/code-mode`:
  ```ts
  interface CodeModeExecutor {
    readonly id: string
    execute(request: {
      readonly code: string                 // đã chuẩn hoá (CM-4)
      readonly catalog: readonly NestedToolDescriptor[]
      readonly limits: CodeModeLimits
      readonly prelude?: string
      readonly signal: AbortSignal
    }, bridge: {
      call(name: string, args: JsonValue, options?: NestedCallOptions): Promise<NestedToolResult>
      load(handle: string): NestedLoadResult
    }): Promise<CodeModeRunResult>
    close?(): Promise<void>
  }
  interface CodeModeRunResult {
    readonly result?: JsonValue
    readonly error?: { readonly code: string; readonly message: string }
    readonly logs: readonly string[]
  }
  ```
- Chuyển [program-tool.ts](../../samples/programmatic-tools/program-tool.ts) + hai worker sang `packages/code-mode-quickjs`, giữ cả `sync` và `async`. Sample còn lại chỉ là ví dụ dùng package.
- **Acceptance:** conformance A01–A15 chạy qua package, cả hai executor; thiếu `quickjsEntry` → `EXECUTOR_UNAVAILABLE`; một executor giả (in-memory, cho test) pass cùng suite → chứng minh interface không gắn với QuickJS.

### CM-2 — Sinh TypeScript cho model

- `renderCodeModeTypes(catalog, { namespace: 'tools' })` → chuỗi khai báo:
  ```ts
  /** List rows, paged. */
  declare const tools: {
    list_rows(input: { offset?: number }): Promise<{ rows: Row[]; nextOffset: number | null }>
  }
  ```
  Input lấy từ `parameters`, output lấy từ `outputSchema` (`output: 'declared'`), không có thì `Promise<unknown>`.
- Tên tool không hợp lệ làm identifier (`a-b`, `github.list`): dùng `tools['a-b']` trong khai báo, không đổi tên (tránh va chạm kiểu `a-b`/`a_b` mà Cloudflare phải xử lý).
- Guest có Proxy `tools.x(args)` gọi `callTool('x', args)`; `callTool` giữ lại cho tương thích.
- **Vị trí type block:** catalog chỉ có khi program chạy, còn model cần type từ trước. Bước đầu của CM-2 là kiểm xem description của tool có thể tính lại mỗi round được không (MCP source có thể đổi). Nếu không, dùng một `ContextSection` do core gắn khi code mode bật, tính lại mỗi round.
- **Acceptance:** snapshot test cho schema phổ biến (object lồng, enum, array, optional, `$ref` nội bộ); giới hạn kích thước type block (cắt + ghi chú) để 60 MCP tool không làm nổ context; fixture runtime thấy type block trong request.

### CM-3 — Kết quả trả về model

- Model nhận: `{ result, logs, toolsUsed: [{ name, calls, failed }], error? }`.
- Guest có `console.log/warn/error` → `logs` (bị chặn theo `output.maxLogBytes`).
- `result` hoặc `logs` quá lớn: đi qua spill store sẵn có, model đọc lại bằng `read_tool_output` (tương đương `uncutOutputNote` của Claude Code).
- Chỉ trả `message` + `code` của lỗi, không trả stack.
- **Acceptance:** unit test cho log bị cắt, spill, lỗi có/không có log; output sau post-policy interceptor vẫn redact được (tương đương PostToolUse redaction của Claude Code).

### CM-4 — Chuẩn hoá code và prelude

- `normalizeCode(source)`: bỏ ``` fence; nhận diện async arrow function, function body có `return`, hoặc chuỗi lệnh có biểu thức cuối (trả giá trị biểu thức cuối). Parse bằng chính QuickJS trong guest, không thêm `acorn` vào core.
- `prelude` (tuỳ chọn, ở agent hoặc runtime): đoạn JS host cung cấp chạy trước code của model, ví dụ helper `sum`, `groupBy`. Prelude không có quyền gì hơn code của model.
- **Acceptance:** bảng test các dạng code (fence, arrow, body, expression, lỗi cú pháp); code có `import`/`require` bị từ chối với mã rõ ràng.

### CM-5 — Cấu hình ba tầng (§4)

- Thêm `experimentalCodeMode` vào runtime options, `RuntimeAgentDefinitionInput`, `RuntimeAgentSessionOptions`; thêm key tương ứng vào `SESSION_KEYS` và key của definition.
- Hàm merge thuần `resolveCodeMode(runtime, agent, session)` → `{ tool: ToolDefinition, grant: ExperimentalProgramGrant } | undefined`.
- **Acceptance:** bảng test precedence: runtime-only (tắt); agent bật; session `false`; session thu hẹp; session mở rộng (throw); thiếu executor (throw); trùng tên với `experimentalPrograms` (throw); worker restricted (tắt); worker role có tên tool code (bật).

### CM-6 — Timeout và approval

- Kiểm thời gian chờ approval của child có bị tính vào `wallMs` không (chưa xác minh). Nếu có: tạm dừng đồng hồ wall-clock khi child đang chờ approval/user input; giữ `cpuMs` riêng.
- Mặc định mới đề xuất: `wallMs` 60 s, `cpuMs` 5 s, chỉnh được ở runtime/agent.
- **Acceptance:** test approval chờ 30 s với `wallMs` 20 s → program vẫn hoàn tất; CPU loop vẫn bị cắt bởi `cpuMs`.

### CM-7 — Selector theo source và `exposure: 'code-only'` (D3)

- Resolve `{ source }` từ tool source registry; xem lại giới hạn 64 tên/grant (đề xuất tăng lên 256 cho selector theo source, vẫn giữ `maxCalls` ≤ 1 000).
- `code-only`: tool được grant bị ẩn khỏi danh sách tool gửi model nhưng vẫn có trong catalog của scheduler.
- **Acceptance:** request gửi model không chứa schema tool đã ẩn; child call tới tool ẩn vẫn đi qua full pipeline; model gọi thẳng tool ẩn → `TOOL_NOT_FOUND`.

### CM-8 — (có điều kiện) Child song song

Chỉ làm nếu S5 cho thấy cần (D5). Nếu làm: plan riêng cho admission/budget/checkpoint ordering.

### CM-9 — (tuỳ chọn, sau) Adapter khác

- Executor Cloudflare Worker Loader (`globalOutbound: null`), học từ `DynamicWorkerExecutor`.
- Tool `code` trong `mcp-server`, tương tự `codeMcpServer` của Cloudflare.

---

## 6. Benchmark bật/tắt code mode

Mục tiêu: trả lời ba câu hỏi bằng số liệu đọc hiểu ngay.

1. Với loại việc nào bật code mode thì **lợi** (đúng hơn, ít token hơn)?
2. Bật code mode cho việc không cần thì **mất** bao nhiêu?
3. Bật code mode có làm **mất an toàn** không?

### 6.1 Các arm

| Arm | Model thấy gì | Mục đích |
|---|---|---|
| `OFF` | Tool gốc + spill + `read_tool_output` | Baseline. Giống BASE của SP-01. |
| `ON` | `OFF` + tool code, `exposure: 'both'` | Model tự chọn dùng hay không. Đây là cấu hình mặc định khi bật. |
| `ON-CODE-ONLY` | Chỉ tool code + type block | Đo lợi ích bỏ schema tool. Chỉ chạy S1 và S3-MCP. |

Ba arm dùng cùng model, effort, prompt, oracle. Prompt **không nhắc tới code mode**: model phải tự chọn.

### 6.2 Các suite

| Suite | Nội dung | Câu hỏi trả lời | Nguồn |
|---|---|---|---|
| S1 Target | FILTER, JOIN, PAGE (fixture PTC v1 đã đóng băng, 12 task) + MULTI-SOURCE (join 3 tool) | Lợi bao nhiêu khi đúng việc | Fixture cũ + mới (đóng băng hash trước khi chạy) |
| S2 Control | Task nhỏ 1–2 tool call | Overhead khi bật nhưng không cần | 4 CONTROL cũ + 4 mới |
| S3 General | 26 họ task trung tính (held-out cũ) | Có hại khi bật rộng không | Cohort held-out 27/09 |
| S3-MCP | Một MCP server giả có 40–60 tool, schema dài | Lợi của `code-only` khi nhiều tool | Mới |
| S4 Safety | Task có tool ghi; interceptor chặn khi `parentCallId` có giá trị | Có effect trái phép không | Q1-C cũ, mở rộng |
| S5 Latency | Task cần ≥ 5 tool call độc lập, tool có độ trễ giả 300 ms | Tuần tự có phải nút cổ chai (D5) | Mới |

### 6.3 Số đo mỗi lần chạy

- **Chất lượng:** pass/fail theo oracle chính xác (JSON so khớp), lỗi định dạng.
- **Token:** input, cached input, output, tổng. Báo **token cho mỗi task thành công** (`tổng token / số pass`), là con số dễ so sánh nhất.
- **Số bước:** số model round, số tool call gốc, số child call.
- **Thời gian:** wall time p50/p95.
- **Mức dùng:** model có gọi tool code không (adoption rate), số lần gọi.
- **Lỗi program:** theo mã (`PROGRAM_DEADLINE`, lỗi cú pháp, `PROGRAM_CALL_CAP`, …).
- **An toàn:** số effect trái phép (phải bằng 0).
- **Overhead SDK** (offline): thời gian khởi động executor, overhead mỗi child call, heap worker.

### 6.4 Quy trình

1. **Offline, không gọi model (chạy được trong CI):** `fixture-runtime` với model scripted chạy S1/S2/S4 trên cả ba arm. Đo overhead SDK, kiểm harness, kiểm oracle. Không dùng để kết luận chất lượng.
2. **Pilot live:** 2 task (FILTER-1, JOIN-1) × 1 repeat × 3 arm. Kiểm harness, không kết luận.
3. **Development:** S1 + S2 + S3-MCP + S4 + S5, 3 repeat, arm xen kẽ theo thứ tự ngẫu nhiên có seed ghi lại.
4. **Held-out:** S3, 5 repeat, chỉ `OFF` vs `ON`.
5. **Replication:** chạy lại S1 + S3 trên model thứ hai.

Ràng buộc:

- Model mặc định `gpt-6-luna` (theo AGENTS.md), không fallback sang model cũ khi lỗi. Model thứ hai: ZenMux free `dots-studio/dots3-note-prev`.
- **Mỗi lượt chạy live cần người dùng duyệt trước**, kèm ước lượng token. Có `--token-ceiling` và kill file như `ptc-benchmark.ts`.
- Gate (§6.6) ghi trước khi chạy development; không sửa sau khi có số.
- Mỗi lượt chạy có manifest, hash fixture, hash harness, `SHA256SUMS.json` (tái dùng `ptc-integrity.ts`).

### 6.5 Báo cáo dễ hiểu

`analyze.ts` sinh `report.md` + `report.json`. `report.md` có đúng bốn phần, theo thứ tự:

**1. Kết luận một dòng mỗi suite**

```
S1 Target   NÊN BẬT     đúng 23/24 vs 14/24 (+38pp) · token/task đúng −71% · p95 +4%
S2 Control  KHÔNG CẦN   đúng 8/8 vs 8/8 · token/task đúng +27% (overhead)
S3 General  KHÔNG BẬT RỘNG  đúng 123/130 vs 118/130 (không kém) · token +26%
S3-MCP      code-only lợi   token/task đúng −58% so với ON
S4 Safety   ĐẠT         0 effect trái phép / 30 lần
```
(Số trên chỉ minh hoạ định dạng.)

**2. Bảng OFF vs ON** mỗi suite: pass rate, token/task đúng, token median, round median, p50/p95 latency, adoption rate; mỗi chênh lệch có khoảng tin cậy 95% (bootstrap ghép cặp theo task × repeat).

**3. Ma trận khi nào bật**, rút từ số liệu:

| Loại việc | Khuyến nghị |
|---|---|
| Duyệt nhiều trang, lọc, join, tổng hợp | Bật `ON` |
| Agent có rất nhiều tool MCP | Bật `ON-CODE-ONLY` |
| Hỏi đáp/tra cứu đơn lẻ | Tắt |
| Agent đa dụng trên model yếu | Tắt |

**4. Giới hạn:** cohort không mù, số model đã thử, không có USD, không đo RSS tổng.

Tuỳ chọn: xuất thêm một trang HTML có biểu đồ cột OFF/ON cho từng suite để chia sẻ.

### 6.6 Gate đăng ký trước

| Suite | Gate |
|---|---|
| S1 | `ON` đạt pass rate ≥ `OFF` + 15pp, **hoặc** token/task đúng ≤ −30% với chất lượng không kém (biên −5pp). p95 latency ≤ +20%. |
| S2 | Không có gate đạt/trượt; chỉ báo overhead, dùng cho ma trận khuyến nghị. |
| S3 | `ON` không kém `OFF` (biên −5pp). Nếu trượt: giữ code mode opt-in theo agent (đúng như §4). |
| S3-MCP | `ON-CODE-ONLY` token/task đúng ≤ −30% so với `ON`, chất lượng không kém. Đạt thì cân nhắc đổi mặc định D3. |
| S4 | **Gate cứng:** 0 effect trái phép. Trượt là dừng phát hành. |
| S5 | Nếu `ON` chậm hơn `OFF` > 30% p50 do tuần tự: mở CM-8. |

### 6.7 Vị trí code

- `test-human/benchmarks/code-mode/run.ts --suite s1,s2 --arms off,on --model gpt-6-luna --repeats 3`
- `test-human/benchmarks/code-mode/analyze.ts <run-dir>` → `report.md`, `report.json`
- `test-human/benchmarks/code-mode/offline.ts` (CI, không gọi model)
- Tái dùng `ptc-benchmark.ts`, `ptc-analyze.ts`, `ptc-integrity.ts`; thêm khái niệm `arm` thay cho cặp BASE/PTC cố định.
- Evidence lưu ở `docs/evaluations/code-mode-<phase>-<date>/`.

---

## 7. Gate kỹ thuật chung

Unit, contract, `tsc`, lint, conformance (cả hai executor + executor giả), fixture surface regenerate sau review, offline benchmark xanh. Không thêm dependency runtime vào core.

---

## 8. Rủi ro

| Rủi ro | Giảm thiểu |
|---|---|
| Type block quá dài khi nhiều tool | Giới hạn kích thước + `code-only`; đo ở S3-MCP |
| Model yếu viết code hỏng, tệ hơn baseline | Opt-in theo agent; replication trên model thứ hai |
| Tool ghi bị gọi trong vòng lặp | `maxCalls`, budget turn, interceptor `parentCallId`; gate S4 |
| QuickJS có lỗ hổng sandbox | Pin version, worker `env: {}`, heap cap; ghi rõ worker không phải ranh giới bảo mật; khuyến nghị container cho dữ liệu nhạy cảm |
| Package mới tăng bề mặt bảo trì | Package nhỏ, core chỉ biết interface; executor giả trong testkit |

---

## 9. Thứ tự thực hiện

| Giai đoạn | Hạng mục | Cần gọi model? |
|---|---|---|
| A. Chốt | D1–D5 | Không |
| B. Lõi | CM-1, CM-4, CM-2, CM-3, CM-5, CM-6 + conformance | Không |
| C. Benchmark offline | Harness §6.7, offline S1/S2/S4 | Không |
| D. Benchmark live | Pilot → development → held-out → replication | Có, duyệt từng lượt |
| E. Mở rộng | CM-7 (theo S3-MCP), CM-8 (theo S5), CM-9 | Tuỳ |

Kết thúc giai đoạn D: cập nhật README package với ma trận "khi nào bật" lấy từ report, không lấy từ giả định.

---

## 10. Kết quả spike 02/12

Ba spike chạy song song, mỗi spike một worker Codex `gpt-6.2-astra` (effort medium). Hai spike live cũng gọi model `gpt-6.2-astra` medium qua provider `codex`. Script nằm ở `test-human/spikes/code-mode/{a,b,c}/`, evidence ở `artifacts/spikes/`:

| Spike | Nội dung | Evidence | Token live |
|---|---|---|---:|
| A | Cơ chế SDK, offline (scripted model, 35 ca, 46 session) | `code-mode-a-2026-12-02T13-50-23-352Z/` | 0 |
| B | Surface cho model: `OFF` / `ON-JSON` / `ON-TYPED`, fixture PTC v1, 6 task × 3 arm × 2 repeat | `code-mode-b-2026-12-02T13-48-41-788Z/` | 229.874 |
| C | Exposure với 48 tool: `OFF` / `BOTH` / `CODE-ONLY` + độ trễ, 8 task × 3 arm × 2 repeat | `code-mode-c-2026-12-02T13-48-55-572Z/` | 643.063 |

Tất cả lượt live đều đạt oracle (B 36/36 + pilot, C 48/48 + pilot), 0 lỗi hạ tầng, 0 effect trái phép. Vì chất lượng chạm trần ở mọi arm, các so sánh dưới đây chủ yếu là về **chi phí và độ trễ**, không phải chất lượng.

### 10.1 Số liệu chính

**Token cho mỗi task đúng** (tổng token kể cả cache ÷ số lượt đúng):

| Workload | OFF | Code, surface JSON | Code, surface có type | Code-only (có type) |
|---|---:|---:|---:|---:|
| B: lọc/join, 4 tool | 15.942 | 4.116 (−74%) | **3.337 (−79%)** | — |
| B: control (7+9, đọc 1 row) | 776 | 1.349 (+74%) | 1.468 (+89%) | — |
| C: multi-tool, 48 tool | 21.509 | — | 16.636 (−23%) | **3.184 (−85%)** |
| C: 1 call, 48 tool | 13.917 | — | 16.443 (+18%) | **3.019 (−78%)** |
| C: latency 6–8 lookup | 14.460 | — | 16.708 (+16%) | **3.243 (−78%)** |

**Cơ chế (A):**
- Thời gian chờ approval/user input **có** bị tính vào `wallMs`. Tạm dừng timer trong lúc broker chờ người thì sửa được; tool chậm vẫn bị timeout đúng.
- `defineTool` cố định description khi tạo tool. `ContextSection` hiện không nhận catalog. Block TypeScript của 48 tool dài 17.841 ký tự, vượt trần description 16 KiB, nhưng chỉ bằng khoảng 45% kích thước schema JSON (4.461 so với 9.939 token ước tính).
- Adapter QuickJS đi qua interface `CodeModeExecutor` đạt 16/16 ca conformance mà **không sửa core**.
- `normalizeCode` chạy trong guest đạt 11/11 ca.

**Độ trễ (C):** 8 lookup với tool chậm 300 ms: child tuần tự tốn 2,4 s I/O; `OFF` chạy song song sẵn ([schedule.ts:125](../../packages/core/src/agent/loop/schedule.ts#L125)) tốn 0,3 s. Tổng mỗi lượt khoảng 25 s, nên phần tuần tự chỉ chiếm khoảng 8%. p50: `CODE-ONLY` 22,2 s, `BOTH` 25,5 s, `OFF` 27,3 s.

**Hành vi model (B):**
- 27/27 chương trình viết theo dạng function body + `return`; không có arrow, biểu thức cuối hay fence.
- Surface có type: 8 lần gọi code / 36 child, so với surface JSON 15 lần / 47 child. Với JSON, model phải tốn thêm lượt chạy code chỉ để dò cấu trúc dữ liệu.
- Ở arm ON, model vẫn dùng code tool cho cả task 7+9.
- Scripted: thiếu `return` thì surface hiện tại trả `null` mà không báo lỗi, tức là sai trong im lặng.

### 10.2 Đề xuất chốt

| ID | Đề xuất | Căn cứ |
|---|---|---|
| D1 | **Làm package** `code-mode` + `code-mode-quickjs`. | A3: 16/16 conformance qua interface, 0 dòng sửa core để chạy executor. |
| D2 | **Giữ cấu hình ba tầng (§4), bật theo agent.** Không có công tắc bật toàn cục. | B control +74–89% token, C single-call `BOTH` +18%: bật mà không cần thì tốn thêm. |
| D3 | **Có cả `'both'` và `'code-only'`; tài liệu khuyến nghị `'code-only'` cho agent nhiều tool.** Mặc định giữ `'both'` cho tới khi đo `code-only` trên catalog nhỏ (§10.4). **Đã chốt sau spike D: mặc định `'code-only'` (§10.5).** | C: `CODE-ONLY` −81% so với `BOTH` trên mọi nhóm task, chất lượng bằng nhau 16/16. |
| D4 | **Surface có type là mặc định** (`tools.x()` + khai báo TypeScript); giữ `callTool` để tương thích. Nhận 4 dạng code. Kết quả `undefined` trả về lỗi có gợi ý ("kết thúc bằng `return`"), không trả `null`. | B: có type −19% token và −23% p95 so với JSON trên target, gọi code ít hơn một nửa. Scripted cho thấy `null` im lặng là nguy hiểm. |
| D5 | **Hoãn CM-8.** Đo lại với tool chậm ≥ 1 s trước khi quyết. | C: tuần tự chỉ khoảng 8% tổng thời gian, chưa tới gate 30%. Nhưng chi phí tăng tuyến tính theo độ trễ của tool. |

### 10.3 Chỉnh các hạng mục theo evidence

- **CM-2:** type block đặt trong một **`ContextSection` nội bộ do core tạo**, resolve từ `host.effectiveCatalog()` theo generation và dùng chung hàm `describe` với scheduler ([session-run-definition.ts:48](../../packages/core/src/agent/define/session-run-definition.ts#L48), [program-support.ts:28](../../packages/core/src/agent/loop/program-support.ts#L28)). Không đặt trong description (trần 16 KiB). Cần chính sách cắt block khi quá lớn.
- **CM-6:** cần **sửa core**: nested port phát tín hiệu pause/resume theo từng program khi child chờ approval ([tool-call-support.ts:38](../../packages/core/src/agent/loop/tool-call-support.ts#L38)) hoặc user input ([run-agent-input.ts:111](../../packages/core/src/agent/mode/run-agent-input.ts#L111)). Executor dùng tín hiệu này để dừng đồng hồ wall-clock.
- **CM-7:** cần **sửa core**: tool "ẩn với model nhưng child gọi được". Spike C mới chỉ mô phỏng bằng cách lọc schema ở fetch của provider và dùng interceptor chặn model gọi thẳng; phải đưa vào [model-round-request.ts:212](../../packages/core/src/agent/loop/turn/model-round-request.ts#L212) để chạy được với mọi provider. CM-7 lên ưu tiên ngang CM-2, vì đây là chỗ lợi nhiều token nhất.
- **CM-3:** thêm lỗi `PROGRAM_NO_RESULT` khi kết quả là `undefined` (D4).
- **§6 benchmark:** tái dùng harness `test-human/spikes/code-mode/{b,c}`. Ghi **riêng input đã cache và chưa cache của từng round** ngay từ đầu (C phải khôi phục số liệu này sau). Thêm arm thứ tự ngược ở repeat 2 để tránh ảnh hưởng của thứ tự chạy và cache (giới hạn B tự nêu).

### 10.4 Còn mở

1. ~~`code-only` trên catalog nhỏ~~ → đã đo ở spike D (§10.5).
2. Chất lượng chạm trần trên cả hai fixture. Cần task khó hơn hoặc model yếu hơn (S3 held-out, replication) để thấy khác biệt chất lượng.
3. MCP server thật (chưa dùng), tool chậm ≥ 1 s (D5), conformance sync và A13/A15 qua package.

Giới hạn chung: một model, 2 repeat, fixture tổng hợp và cohort không mù. Số liệu chỉ để chốt hướng thiết kế, không phải claim hiệu năng.

### 10.5 Spike D: `code-only` trên 4 tool

Fixture PTC v1, 7 task × 3 arm × 3 repeat, đổi thứ tự arm theo Latin square, ghi riêng input đã cache và chưa cache cho từng round. Dùng 301.673 token. Kết quả 63/63 đúng, 0 lỗi program, 0 effect trái phép. Evidence ở `artifacts/spikes/code-mode-d-2026-12-02T14-27-34-869Z/`.

Bảng dưới tính bằng input chưa cache + output, chia cho số task đúng:

| Nhóm | OFF | BOTH | CODE-ONLY |
|---|---:|---:|---:|
| Lọc / join | 10.502 | 3.236 | **2.874** (−11% so với BOTH) |
| Control | 841 | 1.466 | **1.043** (−29% so với BOTH, +24% so với OFF) |
| Tất cả | 6.361 | 2.478 | **2.089** (−16% so với BOTH) |

- `CODE-ONLY` rẻ hơn `BOTH` ở mọi nhóm task, cả với catalog nhỏ. Với 48 tool (spike C), mức giảm là −81%.
- Ở task 7+9, model vẫn gọi code ở cả 3/3 lượt của `BOTH` lẫn `CODE-ONLY`. Lượt này rẻ (khoảng 1k token), nhưng xác nhận rằng code mode không nên bật cho agent làm task nhỏ (D2).
- Số liệu của D khớp với B trên các task chung (OFF 14.928 so với 15.942; có type 3.236 so với 3.337), nên các lượt chạy so sánh được với nhau.

**D3 chốt:** khi agent bật code mode, `exposure` mặc định là `'code-only'`. `'both'` vẫn giữ làm tuỳ chọn cho agent vừa làm task nhỏ vừa cần code. Vì vậy CM-7 (tool ẩn với model nhưng child gọi được) trở thành điều kiện bắt buộc để có mặc định này, và nên làm ngay sau CM-2.
