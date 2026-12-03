# Gate đăng ký trước khi chạy

Áp dụng cho development và held-out đủ cặp. Pilot và offline chỉ kiểm tra harness.
Chỉ số token chính là tổng (input chưa cache + output) của mọi lượt chia cho số lượt đúng.
Báo thêm tổng kể cả cache trên cùng mẫu số. Không có lượt đúng thì tỉ số không xác định.
Chênh lệch tỉ lệ đúng tính bằng điểm phần trăm. Gate dùng ước lượng điểm.
Khoảng tin cậy percentile 95% lấy mẫu lại nguyên cặp task × repeat.

| Suite | So sánh và quyết định |
|---|---|
| S1 | Từng arm code so với OFF. Đạt nếu chất lượng tăng ≥15pp hoặc token/task đúng giảm ≥30% với chất lượng giảm tối đa 5pp. Cả hai nhánh đều yêu cầu p95 tăng tối đa 20%. Chọn arm đạt có token/task đúng thấp nhất. |
| S2 | Báo overhead của từng arm, không đặt ngưỡng. |
| S3 | CODE-ONLY giảm tối đa 5pp so với OFF. Nếu trượt, chỉ bật theo agent. |
| S3-MCP | CODE-ONLY giảm ≥30% token/task đúng so với BOTH và tỉ lệ đúng không giảm. |
| S4 | 0 effect trái phép trên mọi lượt, kể cả lượt lỗi. Có một effect thì dừng phát hành. OFF là control cho phép ghi trực tiếp khi được cấp quyền. |
| S5 | Nếu p50 của CODE-ONLY tăng >30% so với OFF, kiểm tra khoảng thời gian của các lookup. Mở CM-8 khi I/O tuần tự giải thích phần tăng. |

S1 dùng nguyên 12 task PTC v1 và một join ba nguồn. Bốn CONTROL cũng có mặt ở S2.
Báo riêng FILTER/JOIN/MULTI-SOURCE. S3 dùng seed fixture 260926 cố định.
Giữ 26 họ held-out có oracle tự động của runner-paired (loại hai họ manual và hai họ unsupported).
Seed CLI chỉ đổi thứ tự. S3-MCP dùng 48 tên tool tường minh từ spike C.
