# Stream B - yêu cầu bộ dữ liệu để huấn luyện/đo model xoá chữ (v01)

Trạng thái: **đề xuất**, chưa ratify; số liệu "ước lượng" là của tác giả, chưa đo. Bối cảnh: WORKSTATE (20), (22), (24) - ba thử nghiệm
rẻ (chỉnh mask, đổi model có sẵn, fine-tune pilot trên chữ giả) đều không đạt luật đã đăng ký. Tài liệu này nói bộ dữ liệu nào đáng
làm tiếp và cách kiểm nhận nó.

## 1. Mục tiêu của dữ liệu
Hai việc khác nhau, **không trộn**:
- **Bộ đánh giá (eval)**: để biết một cách xoá chữ có tốt hơn LaMa hiện tại không. Nhỏ, sạch, tuyệt đối không dùng để train.
- **Bộ huấn luyện (train)**: để dạy model. Lớn hơn, có thể một phần tổng hợp.
Nên làm **eval trước**: nếu phép đo chưa tin được thì train thêm cũng không biết tốt lên hay không.

## 2. Loại dữ liệu cần (xếp theo giá trị)
| Mã | Loại | Dùng cho | Ghi chú |
|---|---|---|---|
| P | Cặp thật: ảnh CÓ chữ + ảnh SẠCH (hoạ sĩ/designer làm) | eval + train | Tốt nhất. Chữ thật, nền thật, đáp án do người làm. |
| M | Mask chính xác của từng chữ trong ảnh P | eval (và train) | Nếu hai ảnh khớp từng pixel thì mask = vùng khác nhau; vẫn nên có mask rõ ràng. |
| C | Ảnh sạch (không chữ) cùng phong cách với ảnh cần xử lý | train (chữ ghép lên) | Dùng khi không có cặp thật. |
| L | Chữ thật: font SFX/brush/chữ cong có giấy phép dùng thương mại | train (chữ ghép) | Làm chữ giả sát thật hơn font hệ thống. |

## 3. Đặc tả kỹ thuật
- **Định dạng**: PNG không nén mất dữ liệu (không JPEG, không lưu lại nhiều lần); sRGB; độ rộng >= độ rộng trang gốc dùng thật (tối thiểu 1000 px).
- **Cặp P**: hai ảnh **cùng kích thước, cùng khung cắt, khớp từng pixel**; chỉ khác ở chữ. Không dịch, không scale, không nén lại.
- **Mask**: PNG 8-bit, 0 hoặc 255, phủ **mọi pixel của chữ gồm viền, bóng, hiệu ứng**; không thừa quá 3 px quanh chữ.
- **Tên file**: `YYYYMMDD_[nguồn]_[mã]_[số thứ tự]_vNN`; ví dụ `20261210_studioA_P_0001_v01.png` (ảnh có chữ), `..._clean_...`, `..._mask_...`.
- **Metadata (CSV, một dòng mỗi cặp)**: nguồn, hoạ sĩ/chủ sở hữu, giấy phép và phạm vi (xem mục 5), ngôn ngữ chữ, loại chữ, loại nền, ngày.
- **Loại chữ cần phủ**: SFX lớn cách điệu (cong/viền đôi/xoay); chữ nhỏ trên bảng hiệu, màn hình; credit/tên; chữ ngoài khung thoại (suy nghĩ, chú thích). Không cần chữ trong bóng thoại (đã có router).
- **Loại nền cần phủ**: phẳng; gradient; screentone/dot; nét vẽ chi tiết; ảnh/3D render; nền sáng và tối. Mỗi loại >= 10 % của bộ.

## 4. Số lượng (ước lượng, chưa đo)
- **Eval**: 100-150 cặp P, từ >= 2 nguồn/hoạ sĩ **khác** nguồn train; nên cùng loại ảnh sản phẩm sẽ chạy thật.
- **Train**: tối thiểu khoảng 1.000 cặp P, hoặc 3.000+ ảnh C kèm chữ L ghép. Dưới mức này khó thắng LaMa-manga (nhận định, không có thí nghiệm).
- Không dedupe thì số trên vô nghĩa: loại trùng bằng hash ảnh trước khi đếm.

## 5. Quyền sử dụng (ghi cho mỗi file)
Chỉ nhận dữ liệu có **văn bản/ghi nhận** nói rõ: được dùng để huấn luyện model, được phân phối model đã huấn luyện, và (nếu cần) phạm vi thương mại. Dữ liệu của studio: ghi chủ sở hữu và người đồng ý. Dữ liệu ngoài: ghi nguồn và giấy phép nguyên văn. Hỏi bộ phận pháp lý của studio nếu dữ liệu không phải của studio và model sẽ đi vào sản phẩm.

## 6. Cách tạo ít tốn công (chọn một hoặc kết hợp)
1. **File nhiều lớp (PSD/layer)**: nếu đội có file gốc với layer chữ riêng, xuất hai bản (bật/tắt layer chữ) -> cặp P + mask miễn phí. Rẻ nhất, tốt nhất.
2. **Thuê/nhờ hoạ sĩ dọn** N trang đã có chữ theo đặc tả mục 3. Chi phí theo trang; làm eval trước (100-150 trang) rồi mới tính train.
3. **Tự dựng**: lấy ảnh sạch có quyền (C) và nhờ designer đặt chữ thật bằng font/brush có giấy phép (L) trong công cụ có layer; xuất ảnh + mask.
4. **Ảnh mở**: public domain/CC0/CC BY (ghi rõ), dùng làm C, chữ ghép bằng L. Cần kiểm giấy phép từng nguồn.

## 7. Kiểm nhận (script, không bằng mắt)
Mỗi lô khi nhận: (a) hai ảnh của cặp cùng kích thước; (b) mask chỉ 0/255 và phủ toàn bộ vùng khác nhau của cặp (sai số <= 2 px viền); (c) không trùng hash giữa train và eval; (d) mỗi dòng metadata đủ cột bắt buộc, giấy phép không trống; (e) tỷ lệ loại nền/loại chữ đạt mục 3. Lô không đạt trả lại, không sửa tay.

## 8. Việc KHÔNG đổi dù có dữ liệu mới
Luật quyết định "cải thiện" phải đăng ký trước khi đo; bộ eval không dùng để chỉnh siêu tham số; phải chạy lại kiểm tra harness (torch vs ONNX) trước khi chấm.
