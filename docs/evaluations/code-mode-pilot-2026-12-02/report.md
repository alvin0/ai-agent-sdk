## 1. Kết luận

- S1 — CHƯA KẾT LUẬN · đúng OFF 1/2, BOTH 2/2, CODE-ONLY 2/2.

## 2. So sánh ghép cặp

### S1

| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |
|---|---|---:|---:|---:|
| off → both | Đúng (%) | 50 | 100 | 50 [0, 100] |
| off → both | Token/task đúng chưa cache | 27429 | 3738 | -23691 [—] |
| off → both | Token/task đúng kể cả cache | 60965 | 3738 | -57227 [—] |
| off → both | Token trung vị | 30482.5 | 3738 | -26744.5 [-49296, -4193] |
| off → both | Số vòng trung vị | 6 | 2 | -4 [-7, -1] |
| off → both | Thời gian p50 (ms) | 61865.56 | 16900.16 | -44965.4 [-66389.61, -23541.19] |
| off → both | Thời gian p95 (ms) | 90204.83 | 23815.22 | -66389.61 [-66389.61, -23541.19] |
| off → both | Lượt dùng code (%) | 0 | 100 | 100 [100, 100] |
| off → code-only | Đúng (%) | 50 | 100 | 50 [0, 100] |
| off → code-only | Token/task đúng chưa cache | 27429 | 3323 | -24106 [—] |
| off → code-only | Token/task đúng kể cả cache | 60965 | 3323 | -57642 [—] |
| off → code-only | Token trung vị | 30482.5 | 3323 | -27159.5 [-49696, -4623] |
| off → code-only | Số vòng trung vị | 6 | 2 | -4 [-7, -1] |
| off → code-only | Thời gian p50 (ms) | 61865.56 | 16963.24 | -44902.32 [-67620.02, -22184.63] |
| off → code-only | Thời gian p95 (ms) | 90204.83 | 22584.81 | -67620.02 [-67620.02, -22184.63] |
| off → code-only | Lượt dùng code (%) | 0 | 100 | 100 [100, 100] |

S1 riêng FILTER/JOIN/MULTI-SOURCE · both so với OFF · Δ token/task đúng -23691.
S1 riêng FILTER/JOIN/MULTI-SOURCE · code-only so với OFF · Δ token/task đúng -24106.

## 3. Khi nào bật

| Suite | Khuyến nghị |
|---|---|
| S1 | Chưa đủ dữ liệu live cho khuyến nghị. |

## 4. Giới hạn

Cohort tác giả đã thấy. Một cấu hình model live. Không quy đổi USD. Không đo RSS tổng. Bootstrap theo task × repeat, 2.000 mẫu. Pilot chỉ kiểm tra harness.
netPerPass dùng input chưa cache + output của mọi lượt chia số lượt đúng. totalPerPass tính cả cache.
p50/p95 tính bằng ms.
Δ là arm sau trừ arm gốc. CI ghi — khi một mẫu bootstrap có 0 lượt đúng và tỉ số không xác định.
