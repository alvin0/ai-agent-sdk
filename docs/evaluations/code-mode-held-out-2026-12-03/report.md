## 1. Kết luận

- S3 — code-only đạt (0.0pp, token/task đúng 28.5%, p95 -28.4%) · đúng OFF 120/130, CODE-ONLY 120/130.

## 2. So sánh ghép cặp

### S3

| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |
|---|---|---:|---:|---:|
| off → code-only | Đúng (%) | 92.31 | 92.31 | 0 [-3.85, 4.62] |
| off → code-only | Token/task đúng chưa cache | 1440.39 | 1850.41 | 410.02 [210.04, 567.31] |
| off → code-only | Token/task đúng kể cả cache | 1528.92 | 2012.54 | 483.62 [271.67, 692.67] |
| off → code-only | Token trung vị | 1040 | 1511 | 471 [454, 482] |
| off → code-only | Số vòng trung vị | 2 | 2 | 0 [0, 0] |
| off → code-only | Thời gian p50 (ms) | 2796.03 | 3141.27 | 345.23 [212.37, 472.2] |
| off → code-only | Thời gian p95 (ms) | 8412.59 | 6021.19 | -2391.4 [-38020.72, 635.8] |
| off → code-only | Lượt dùng code (%) | 0 | 83.08 | 83.08 [76.15, 89.23] |


## 3. Khi nào bật

| Suite | Khuyến nghị |
|---|---|
| S3 | Có thể bật trên cohort đã đo nếu chi phí phù hợp. |

## 4. Giới hạn

Cohort tác giả đã thấy. Một cấu hình model live. Không quy đổi USD. Không đo RSS tổng. Bootstrap theo task × repeat, 2.000 mẫu. Pilot chỉ kiểm tra harness.
netPerPass dùng input chưa cache + output của mọi lượt chia số lượt đúng. totalPerPass tính cả cache.
Lượt infra (infra attempts): 0.
p50/p95 tính bằng ms.
Δ là arm sau trừ arm gốc. CI ghi — khi một mẫu bootstrap có 0 lượt đúng và tỉ số không xác định.
