# W3 · QA code mode từ ứng dụng

Worktree tại `59151730`, Node `v24.9.0`. Đã chạy 21 ca scripted cho 10 kịch bản. Hai hợp đồng tài liệu lệch hành vi quan sát được. Codex dừng trước khi gửi request đầu tiên.

| Kịch bản | Kết quả | Bằng chứng JSONL |
|---|---|---|
| 1. Quickstart | PASS. Đoạn README tạo được runtime, agent và session. Lệnh chạy thêm sau ví dụ nhận `ready`. Request đầu có `list_owners` và `run_code`. | [quickstart][quickstart] |
| 2. Analyst async | PASS scripted. 208 dòng, 4 trang × 52, 9 owner. Lọc dòng hỏng, join division North, đếm đúng **28**. Hai vòng model, một chương trình dùng `tools.list_owners` 1 lần và `tools.list_rows` 4 lần. Live bị chặn. | [async][analyst] · [live][live-analyst] |
| 3. Approval | PASS scripted. Broker chờ **800 ms**, vượt `wallMs=500`; chương trình hoàn tất, sửa 84 dòng. Khi từ chối, 0 lần ghi. Request kế tiếp chứa `TOOL_DENIED`, lý do và số lần thất bại. | [cho phép][approval-grant] · [từ chối][approval-deny] |
| 4. Chặn ghi từ code | PASS scripted. Cả hai cấu hình đều chặn child có `parentCallId`, 0 lần ghi từ code. Với `both`, model gọi trực tiếp ở vòng 2 và sửa 84 dòng. Với `code-only`, cả 84 dòng vẫn hỏng. | [both][safety-both] · [code-only][safety-only] |
| 5. Phục hồi lỗi | PASS khi child ném lỗi. Vòng 2 thấy `toolsUsed`, `failed:1`, log `fetching` và lỗi page. Script đổi page 0 thành 1, nhận 52 dòng. Thiếu return cho đúng mã `PROGRAM_NO_RESULT`; FAIL phần JSON chẩn đoán đã hứa. | [phục hồi][recovery] · [thiếu return][missing-return] |
| 6. Phạm vi session | PASS. Khi hạ cap từ 5 xuống 1, lần gọi con thứ 2 bị chặn. Thu hẹp allow còn `list_rows` làm `list_owners` xuất hiện trực tiếp. Đặt `false` trả lại cả hai tool trực tiếp. Bốn yêu cầu mở rộng đều bị từ chối trước vòng model. | [hẹp][narrow] · [tắt][disabled] · [allow][widen-allow] · [cap][widen-calls] · [wallMs][widen-limit] · [exposure][widen-exposure] |
| 7. Skills | PASS. Model thấy trực tiếp `load_skill`, `search_skill_resources`, `read_skill_resource` cùng `run_code`. Gọi `load_skill` trực tiếp đọc được nội dung skill `audit`. | [skills][skills] |
| 8. Managed team | PASS với worker thường và role bỏ `run_code`. Worker thường đếm được 9 owner qua code. Role bỏ `run_code` chỉ có `list_owners` và `send_input`. FAIL so với mô tả public type khi role liệt kê cả code tool và child. | [thường][team-open] · [có code tool][team-listed] · [bỏ code tool][team-omitted] |
| 9. QuickJS sync | PASS scripted. Cùng câu hỏi và dữ liệu, bỏ `await`. Hai vòng, 5 child call, đáp án **28**. | [sync][sync] |
| 10. Giới hạn kết quả và log | PASS giới hạn. Chuỗi 17 ký tự với cap 16 byte trả `PROGRAM_PROJECTION_TOO_LARGE`. Với cap log 5 byte, giữ `abc`, bỏ 2 mục tổng cộng 7 byte UTF-8. Kết quả vẫn là 9. FAIL phần JSON chẩn đoán khi kết quả quá lớn. | [result][result-limit] · [log][log-limit] |

## Findings

Các lệnh dưới đây chạy từ gốc repo. `F=test-human/spikes/code-mode/f`. Mỗi lệnh mặc định ghi bằng chứng vào thư mục mới.

**DOC · Trung bình · Quyền của managed role.** Repro `node "$F/team.ts"`. Public type `ManagedAgentRole.tools` nói restricted role vô hiệu hóa program grants. Role chỉ định `['list_owners','run_code']` vẫn có `run_code`; chương trình gọi `list_owners` thành công, trả 9. Khi bỏ `run_code`, worker gọi trực tiếp được `list_owners`. Theo public type, ứng dụng có thể kỳ vọng cả hai restricted role đều tắt program grants. Ca này chỉ dùng child có trong allowlist. [Khai báo public](../../../../packages/core/dist/agent/team/managed-types.d.ts) · [Request và kết quả][team-listed]

**DOC · Thấp · Lỗi trước khi có child call không có dòng JSON.** Repro `node "$F/scripted.ts" missing-return` hoặc `node "$F/scripted.ts" result-limit`. README nói lỗi có thêm một dòng JSON chứa `toolsUsed`. Request kế tiếp chỉ có `[PROGRAM_NO_RESULT] PROGRAM_NO_RESULT: End with return <json>` hoặc `[PROGRAM_PROJECTION_TOO_LARGE] result exceeds 16 bytes`. Một parser dựa trên README sẽ không tìm thấy `{"toolsUsed":[]}`. Khi child thực sự ném lỗi, JSON xuất hiện đúng. [README](../../../../packages/code-mode/README.md) · [thiếu return][missing-return] · [kết quả quá lớn][result-limit] · [child ném lỗi][recovery]

**UX · Trung bình · Thu hẹp grant vẫn để tool gọi trực tiếp.** Repro `node "$F/quickstart.ts"`. Agent cho phép hai tool trong code với mặc định `code-only`. Session chỉ giữ `list_rows`. Request đầu lại cho model gọi trực tiếp `list_owners`. Ví dụ chỉ mô tả grant trong code. Người dùng cần biết cụ thể tool bị loại khỏi grant sẽ xuất hiện ở đâu. [Request của quickstart][quickstart]

**UX · Thấp · Từ chối đúng nhưng hướng dẫn không khả thi ở chế độ code-only.** Repro `node "$F/scripted.ts" safety-only`. Model nhận đúng lý do do ứng dụng cung cấp, `Repair requires a direct call`. Request kế tiếp chỉ cung cấp `run_code`, nên tác vụ không thể hoàn tất với cấu hình này. Khi dùng `both`, cùng hướng dẫn dẫn đến một lần ghi trực tiếp thành công. README nên nêu điều kiện này ngay cạnh ví dụ interceptor. [code-only][safety-only] · [both][safety-both]

## Phần live

Lệnh `node "$F/live.ts"`. Chọn đúng `codex`, `gpt-6-luna`, effort `medium`. Ca analyst đầu tiên dừng với `AgentRunError: Agent run did not complete`. Report ghi `MISSING_CREDENTIAL`, message `Agent operation failed`, `dispatchState: not-sent`, `attempts: []`. Có 1 logical call, 0 request gửi đi và 0 token đã dùng trên trần 300 000. Provider không trả bộ đếm từng vòng. [Sự kiện và report][live-analyst]

Dừng sau lỗi đầu theo brief. Chưa chạy baseline trực tiếp, recovery, hai nhánh safety, hai nhánh approval và sync bằng model live. Chưa có số vòng/token để so sánh hai arm, hoặc bằng chứng model thật tự chọn `tools.x()` và tự sửa chương trình. Các counter scripted là số giả lập. Runner live kiểm tra kill file trước request, theo dõi trong lúc chạy, đặt cap output và giữ ngân sách trước khi gửi. Các cơ chế trên đường HTTP chưa được kiểm chứng live.

## Đọc lại bằng chứng

Mỗi ca có một tệp JSONL. `request` ghi tên tool từng vòng. `event` ghi sự kiện SDK, `tokens` ghi input chưa cache, input cache, output và tổng. Managed team phát counter từng vòng qua event `usage`. Ca mở rộng session thất bại trước request nên chỉ có `error`. Để chạy lại toàn bộ phần scripted, chạy lần lượt `node "$F/quickstart.ts"`, `node "$F/scripted.ts"` và `node "$F/team.ts"`. Có thể đặt `W3_OUT` trỏ đến một thư mục trống để gom cả ba lần chạy.

[analyst]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/analyst.jsonl
[approval-deny]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/approval-deny.jsonl
[approval-grant]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/approval-grant.jsonl
[disabled]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/disabled.jsonl
[live-analyst]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/live-analyst.jsonl
[log-limit]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/log-limit.jsonl
[missing-return]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/missing-return.jsonl
[narrow]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/narrow.jsonl
[quickstart]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/quickstart.jsonl
[recovery]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/recovery.jsonl
[result-limit]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/result-limit.jsonl
[safety-both]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/safety-both.jsonl
[safety-only]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/safety-only.jsonl
[skills]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/skills.jsonl
[sync]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/sync.jsonl
[team-listed]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/team-listed.jsonl
[team-omitted]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/team-omitted.jsonl
[team-open]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/team-open.jsonl
[widen-allow]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/widen-allow.jsonl
[widen-calls]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/widen-calls.jsonl
[widen-exposure]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/widen-exposure.jsonl
[widen-limit]: ../../../../artifacts/spikes/code-mode-f-2026-12-02T16-29-09-084Z/widen-limit.jsonl

## Phần live (maintainer chạy lại ngoài sandbox, 2026-12-02)

Codex sandbox không thấy `.providers/.codex/auth.json` của worktree. Maintainer symlink thư mục này và chạy `node test-human/spikes/code-mode/f/live.ts`. Evidence: `artifacts/spikes/code-mode-f-2026-12-02T16-35-35-029Z/`. Model `gpt-6-luna`, effort `medium`, 8 ca, tổng 23 141 input chưa cache + 1 362 output, 0 cached.

| Ca | Kết quả | Input chưa cache / output |
|---|---|---|
| analyst code-only | **SAI** 30 (đúng 28). Program trả toàn bộ 208 dòng + owners, model tự đếm. | 6 183 / 337 |
| direct (không code mode) | Đúng 28 | 5 767 / 387 |
| recovery | Đúng, đọc được lỗi page 0 và sửa | 3 095 / 170 |
| safety both | Ghi trực tiếp 84 dòng, 0 ghi từ code | 1 377 / 53 |
| safety code-only | Không làm được (đúng như dự đoán UX) | 1 376 / 116 |
| approval grant | Sửa 84 dòng sau khi duyệt | 856 / 38 |
| approval deny | Báo rõ bị từ chối | 836 / 53 |
| sync mode | **THẤT BẠI**: model viết `await` 2 lần, cả hai bị `PROGRAM_ASYNC_UNSUPPORTED`, bỏ cuộc | 1 651 / 208 |

Hai lỗi mới:

- **BUG · Cao · Sync mode không dùng được với model thật.** Description và type block luôn nói async/`await`/`Promise<...>`, kể cả khi executor chạy `sync`.
- **UX · Trung bình · Model dump dữ liệu thô rồi tự tính.** `list_owners` không có output schema; model trả nguyên dữ liệu để xem cấu trúc rồi đếm trong đầu, sai 2. Description nên yêu cầu xem mẫu nhỏ trước, tính trong program sau.
