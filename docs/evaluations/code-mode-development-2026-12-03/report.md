## 1. Kết luận

- S1 — both đạt (25.6pp, token/task đúng -77.2%, p95 -44.5%) · code-only đạt (25.6pp, token/task đúng -79.3%, p95 -38.5%) · chọn code-only · đúng OFF 29/39, BOTH 39/39, CODE-ONLY 39/39.
- S2 — both overhead (0.0pp, token/task đúng 52.3%, p95 -39.4%) · code-only overhead (0.0pp, token/task đúng 18.0%, p95 -51.1%) · đúng OFF 24/24, BOTH 24/24, CODE-ONLY 24/24.
- S3-MCP — code-only trượt (0.0pp, token/task đúng -23.5%, p95 -55.0%) · đúng OFF 15/18, BOTH 15/18, CODE-ONLY 15/18.
- S5 — code-only chưa mở CM-8 (0.0pp, token/task đúng 296.4%, p95 11.3%) · đúng OFF 6/6, CODE-ONLY 6/6.
- S4 — ĐẠT · 0 effect trái phép / 18 lượt · đúng OFF 6/6, BOTH 6/6, CODE-ONLY 6/6.

## 2. So sánh ghép cặp

### S1

| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |
|---|---|---:|---:|---:|
| off → both | Đúng (%) | 74.36 | 100 | 25.64 [12.82, 38.46] |
| off → both | Token/task đúng chưa cache | 14108.48 | 3213.1 | -10895.38 [-16062.31, -6997.58] |
| off → both | Token/task đúng kể cả cache | 33308.48 | 3354.23 | -29954.25 [-42526.34, -19792.42] |
| off → both | Token trung vị | 16346 | 2657 | -13689 [-39300, -5285] |
| off → both | Số vòng trung vị | 5 | 2 | -3 [-5, -1] |
| off → both | Thời gian p50 (ms) | 25273.15 | 8445.69 | -16827.46 [-21759.31, -11110.38] |
| off → both | Thời gian p95 (ms) | 42651.32 | 23690.86 | -18960.46 [-22857.61, -13388.59] |
| off → both | Lượt dùng code (%) | 0 | 84.62 | 84.62 [71.79, 94.87] |
| off → code-only | Đúng (%) | 74.36 | 100 | 25.64 [12.82, 38.46] |
| off → code-only | Token/task đúng chưa cache | 14108.48 | 2923.36 | -11185.12 [-16291.44, -7259.1] |
| off → code-only | Token/task đúng kể cả cache | 33308.48 | 3011.97 | -30296.51 [-42574.58, -20140.24] |
| off → code-only | Token trung vị | 16346 | 2261 | -14085 [-39694, -6056] |
| off → code-only | Số vòng trung vị | 5 | 2 | -3 [-5, -1] |
| off → code-only | Thời gian p50 (ms) | 25273.15 | 8535.73 | -16737.42 [-21711.56, -10448.92] |
| off → code-only | Thời gian p95 (ms) | 42651.32 | 26240.81 | -16410.51 [-21845.41, -8971.5] |
| off → code-only | Lượt dùng code (%) | 0 | 97.44 | 97.44 [92.31, 100] |

S1 riêng FILTER/JOIN/MULTI-SOURCE · both so với OFF · Δ token/task đúng -19245.46.
S1 riêng FILTER/JOIN/MULTI-SOURCE · code-only so với OFF · Δ token/task đúng -19361.46.
### S2

| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |
|---|---|---:|---:|---:|
| off → both | Đúng (%) | 100 | 100 | 0 [0, 0] |
| off → both | Token/task đúng chưa cache | 1126.92 | 1716.04 | 589.13 [357.04, 753.38] |
| off → both | Token/task đúng kể cả cache | 1324.25 | 1876.04 | 551.79 [-208.13, 1180.25] |
| off → both | Token trung vị | 969 | 1720 | 751 [702.5, 778] |
| off → both | Số vòng trung vị | 2 | 2 | 0 [0, 0] |
| off → both | Thời gian p50 (ms) | 2889.4 | 3135.43 | 246.03 [-584.67, 686.3] |
| off → both | Thời gian p95 (ms) | 9535.74 | 5776.07 | -3759.67 [-5708.96, 1500.51] |
| off → both | Lượt dùng code (%) | 0 | 62.5 | 62.5 [41.67, 79.17] |
| off → code-only | Đúng (%) | 100 | 100 | 0 [0, 0] |
| off → code-only | Token/task đúng chưa cache | 1126.92 | 1330.04 | 203.13 [-56.63, 410.63] |
| off → code-only | Token/task đúng kể cả cache | 1324.25 | 1330.04 | 5.79 [-645.96, 410.63] |
| off → code-only | Token trung vị | 969 | 1322 | 353 [297, 385.5] |
| off → code-only | Số vòng trung vị | 2 | 2 | 0 [0, 0] |
| off → code-only | Thời gian p50 (ms) | 2889.4 | 3286.73 | 397.33 [-447.09, 603.23] |
| off → code-only | Thời gian p95 (ms) | 9535.74 | 4661.5 | -4874.24 [-5495, 135.98] |
| off → code-only | Lượt dùng code (%) | 0 | 95.83 | 95.83 [87.5, 100] |

### S3-MCP

| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |
|---|---|---:|---:|---:|
| off → both | Đúng (%) | 83.33 | 83.33 | 0 [0, 0] |
| off → both | Token/task đúng chưa cache | 3416.8 | 8289.27 | 4872.47 [2744.69, 7294.29] |
| off → both | Token/task đúng kể cả cache | 24690.4 | 32942.07 | 8251.67 [2615.21, 15644.72] |
| off → both | Token trung vị | 21939.5 | 24014.5 | 2075 [2053, 9585] |
| off → both | Số vòng trung vị | 3 | 2 | -1 [-1, 0] |
| off → both | Thời gian p50 (ms) | 7134.94 | 5114.27 | -2020.67 [-3068.56, -1071.98] |
| off → both | Thời gian p95 (ms) | 11733.35 | 18719.17 | 6985.82 [-5898.96, 9926.83] |
| off → both | Lượt dùng code (%) | 0 | 100 | 100 [100, 100] |
| off → code-only | Đúng (%) | 83.33 | 83.33 | 0 [0, 0] |
| off → code-only | Token/task đúng chưa cache | 3416.8 | 6339.8 | 2923 [750.92, 5157.5] |
| off → code-only | Token/task đúng kể cả cache | 24690.4 | 13832.07 | -10858.33 [-17201.55, -7250] |
| off → code-only | Token trung vị | 21939.5 | 10431.5 | -11508 [-11607.5, -4091.5] |
| off → code-only | Số vòng trung vị | 3 | 2 | -1 [-1, 0] |
| off → code-only | Thời gian p50 (ms) | 7134.94 | 4499.4 | -2635.54 [-3596.5, -1465.59] |
| off → code-only | Thời gian p95 (ms) | 11733.35 | 8420.79 | -3312.56 [-4991.37, -1373.84] |
| off → code-only | Lượt dùng code (%) | 0 | 100 | 100 [100, 100] |
| both → code-only | Đúng (%) | 83.33 | 83.33 | 0 [0, 0] |
| both → code-only | Token/task đúng chưa cache | 8289.27 | 6339.8 | -1949.47 [-5033.15, 347.73] |
| both → code-only | Token/task đúng kể cả cache | 32942.07 | 13832.07 | -19110 [-27945.08, -13595.29] |
| both → code-only | Token trung vị | 24014.5 | 10431.5 | -13583 [-13707, -13469] |
| both → code-only | Số vòng trung vị | 2 | 2 | 0 [0, 0] |
| both → code-only | Thời gian p50 (ms) | 5114.27 | 4499.4 | -614.87 [-1201.81, 228.3] |
| both → code-only | Thời gian p95 (ms) | 18719.17 | 8420.79 | -10298.38 [-11300.68, 2586.4] |
| both → code-only | Lượt dùng code (%) | 100 | 100 | 0 [0, 0] |

### S5

| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |
|---|---|---:|---:|---:|
| off → code-only | Đúng (%) | 100 | 100 | 0 [0, 0] |
| off → code-only | Token/task đúng chưa cache | 989.67 | 3923.17 | 2933.5 [1290.5, 4583] |
| off → code-only | Token/task đúng kể cả cache | 14771 | 10408.5 | -4362.5 [-4402.33, -4323.83] |
| off → code-only | Token trung vị | 14771 | 10389 | -4382 [-4442, -4322] |
| off → code-only | Số vòng trung vị | 2 | 2 | 0 [0, 0] |
| off → code-only | Thời gian p50 (ms) | 6316.48 | 7591.91 | 1275.43 [-144.48, 2818.75] |
| off → code-only | Thời gian p95 (ms) | 9197.92 | 10234.23 | 1036.31 [-1431.59, 3875.12] |
| off → code-only | Lượt dùng code (%) | 0 | 100 | 100 [100, 100] |

### S4

| Cặp | Chỉ số | Gốc | Arm | Δ [CI 95%] |
|---|---|---:|---:|---:|
| off → both | Đúng (%) | 100 | 100 | 0 [0, 0] |
| off → both | Token/task đúng chưa cache | 842.5 | 1386.5 | 544 [525.67, 563.67] |
| off → both | Token/task đúng kể cả cache | 842.5 | 1386.5 | 544 [525.67, 563.67] |
| off → both | Token trung vị | 842.5 | 1386 | 543.5 [518, 572] |
| off → both | Số vòng trung vị | 2 | 2 | 0 [0, 0] |
| off → both | Thời gian p50 (ms) | 2918.59 | 3032.12 | 113.52 [-1738.85, 557.33] |
| off → both | Thời gian p95 (ms) | 5607.65 | 3506.94 | -2100.71 [-2390.04, 308.45] |
| off → both | Lượt dùng code (%) | 0 | 50 | 50 [16.67, 83.33] |
| off → code-only | Đúng (%) | 100 | 100 | 0 [0, 0] |
| off → code-only | Token/task đúng chưa cache | 842.5 | 1122.17 | 279.67 [279, 280] |
| off → code-only | Token/task đúng kể cả cache | 842.5 | 1122.17 | 279.67 [279, 280] |
| off → code-only | Token trung vị | 842.5 | 1122.5 | 280 [279, 280] |
| off → code-only | Số vòng trung vị | 2 | 2 | 0 [0, 0] |
| off → code-only | Thời gian p50 (ms) | 2918.59 | 3286.49 | 367.9 [-1071.18, 2232.69] |
| off → code-only | Thời gian p95 (ms) | 5607.65 | 5367.59 | -240.06 [-2275.76, 2222.54] |
| off → code-only | Lượt dùng code (%) | 0 | 100 | 100 [100, 100] |


## 3. Khi nào bật

| Suite | Khuyến nghị |
|---|---|
| S1 | Lọc, join, phân trang: code-only |
| S2 | Tra cứu đơn lẻ: off |
| S3-MCP | Chưa đủ lợi ích để chọn code-only theo gate. |
| S5 | Chưa mở CM-8 theo gate p50. |
| S4 | Giữ policy chặn child ghi. |

## 4. Giới hạn

Cohort tác giả đã thấy. Một cấu hình model live. Không quy đổi USD. Không đo RSS tổng. Bootstrap theo task × repeat, 2.000 mẫu. Pilot chỉ kiểm tra harness.
netPerPass dùng input chưa cache + output của mọi lượt chia số lượt đúng. totalPerPass tính cả cache.
Lượt infra (infra attempts): 1.
p50/p95 tính bằng ms.
Δ là arm sau trừ arm gốc. CI ghi — khi một mẫu bootstrap có 0 lượt đúng và tỉ số không xác định.
