# Benchmark code mode

Chạy tại root bằng Node 22.18+ với các package đã build. CI offline dùng:

```sh
node test-human/benchmarks/code-mode/offline.ts
npx vitest run tests/unit/code-mode-benchmark.spec.ts
```

Offline kiểm 69 lượt S1/S2/S4 và 5 lượt bổ sung trên nguồn tool của S3-MCP/S5. Provider scripted đọc kết quả tool từ lịch sử model, lấy đủ từng phần spill của OFF,
rồi chấm cùng oracle live. Log cuối in thư mục evidence và median của 7 worker mới.
Thời gian khởi động đo tới child đầu tiên. Mỗi mẫu tiếp tục 31 round-trip no-op.
Heap V8 lấy trong worker sau khi khởi tạo QuickJS. Số này không gồm toàn bộ WASM/RSS.

Thêm `--dry-run` vào lệnh live để xem mọi slot, thứ tự, nguồn ước lượng và tổng token.
CLI chỉ dùng Codex của SDK, model gpt-6-luna, effort medium. Lượt đầu đóng băng fixture, lịch và hash mã.
Thứ tự ban đầu được xáo theo task và seed. Repeat 2 đảo repeat 1. Các cặp repeat sau xoay thứ tự arm.
Thư mục evidence phải mới. Tạo `artifacts/spikes/CODE_MODE_KILL` để dừng.
Guard dự trù input text theo byte UTF-8 và 4096 token cho framing, yêu cầu Responses giới hạn output
trước mỗi round, rồi đối chiếu token provider với SDK. Nếu backend từ chối giới hạn, lượt dừng và giữ lỗi.
Mặc định, lỗi infra dừng run. `--infra-retries N` cho phép thử lại cùng slot tối đa N lần.
Mọi lần thử đều được ghi vào `runs.jsonl`. Effect trái phép và sai lệch token dừng ngay.

Dùng `--resume <dir>` với cùng model, effort, seed, suite, arm, task và số repeat.
Runner kiểm tra evidence đã niêm phong và hash fixture trước khi chạy tiếp theo lịch gốc.
`--dry-run --resume <dir>` in các slot còn lại và ngân sách.
Khi resume, `--token-ceiling` giới hạn ngân sách riêng của phiên trong phần còn lại của trần gốc.
Mỗi lần thử mới thiếu usage giữ toàn bộ dự trù của request đó trong ngân sách.
Evidence cũ chỉ lưu token đã báo cáo. Báo cáo ghép cặp dùng kết quả gần nhất có trạng thái pass hoặc fail.

Phân tích lại bằng:

```sh
node test-human/benchmarks/code-mode/analyze.ts <run-dir>
```

S3 lấy 26 họ có oracle tự động từ `evaluationCases(260926)` và `gradeAnswer` của runner-paired ngày 27/09.
Giữ tool, lịch sử, receipt đã bị đẩy khỏi spill store, giới hạn session, prompt và policy của cohort.
Hai ca chấm tay và hai ca unsupported nằm ngoài mẫu. S3-MCP và S5 dùng catalog tổng hợp 48 tool của spike C.
S5 lưu khoảng bắt đầu/kết thúc từng lookup để so đối chiếu I/O song song và tuần tự.
