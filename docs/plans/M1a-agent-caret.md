# M1a: con trỏ riêng cho AI

> Viết khi app còn mang tên tạm "Nghiên" (`nghien-*`). Nay là **Bút**, `tubao-but-*`. Trong bộ Tứ Bảo, "Nghiên" là app bảng tính.

Vấn đề: AI và người dùng chung `session.sel`. AI `select_text` làm con trỏ người dùng nhảy, người
dùng gõ lúc đó sẽ đè lên đoạn AI vừa chọn.

## Thiết kế

### 1. `nghien-core/src/track.rs` (module thuần, không biết Session)
`pub fn track(old: &Document, new: &Document, pos: &Pos, bias: Bias) -> Pos`: vị trí tương ứng của `pos` sau một lần sửa.
- Story không còn -> đầu Body. Kết quả luôn qua `new.clamp(..)`.
- Theo từng cấp container (`Blocks = Vec<Arc<Block>>`): tìm đầu chung và đuôi chung. So bằng `Arc::ptr_eq`
  trước, chỉ so nội dung khi con trỏ khác (engine có thể dựng lại khối giống hệt). Khối ở đầu chung giữ
  nguyên chỉ số, ở đuôi chung thì dời theo hiệu số.
- Khối nằm trong phần giữa bị đổi:
  - số khối giữa cũ == mới: ghép theo thứ tự; đoạn văn thì so chữ (đầu/đuôi chung), bảng thì xuống
    hàng/ô (cùng cách đầu/đuôi chung cho hàng, rồi ô), đệ quy.
  - khác số khối: nối chữ các đoạn văn ở giữa bằng `\n` (bảng tính là một ký tự thay thế), so đầu/đuôi
    chung trên chuỗi nối rồi đổi ngược về (khối, offset). Xử lý được Enter, gộp đoạn, dán nhiều đoạn.
    Vị trí trong bảng ở phần giữa mà tìm được đúng bảng đó (ptr_eq/bằng nội dung) thì theo bảng.
- Vị trí nằm trong đoạn chữ bị thay: về đầu hoặc cuối đoạn thay theo `Bias`. Chèn ngay tại con trỏ:
  `Bias::Before` đứng yên, `Bias::After` đi theo. Con trỏ (vùng chọn rỗng) dùng Before; vùng chọn:
  đầu dùng After, cuối dùng Before (vùng chọn không phình ra). Chọn mà bị xoá hết thì thành con trỏ.
- Offset luôn ở ranh giới grapheme (đầu/đuôi chung không được cắt giữa chữ có dấu tổ hợp).
- `pub fn track_selection(old, new, &Selection) -> Selection` giữ chiều anchor/focus.

### 2. `EditorCore`
- Thêm `agent_sel: Option<Selection>`. `session.sel` LUÔN là của người dùng ngoài lúc chạy `agent_call`.
- `agent_call`: cất trạng thái của người dùng (`sel`, `pending` nếu `waiting()`, `goal_x`, `page_hint`, `math`
  nếu với tới được, clipboard* và `painter`), đặt `sel` = `agent_sel` hoặc vùng chọn người dùng nếu AI chưa
  có, chạy, lấy `sel` ra làm `agent_sel`, rồi trả lại trạng thái người dùng với `track_selection`.
  Phải trả lại cả khi lệnh lỗi. Clipboard của AI giữ riêng, không bao giờ lẫn vào clipboard người dùng.
- Mọi sửa đổi của người dùng (gõ, IME, xoá, dán, định dạng, undo/redo, hoàn tác lượt AI) dời `agent_sel` bằng
  `track_selection`. Làm ở MỘT chỗ bọc chung, chỉ clone document khi `agent_sel.is_some()`.
- `undo_agent_turn`: con trỏ người dùng được dời theo, không nhảy về chỗ của AI.
- Cmd+Z thường của người dùng: giữ như engine (nhảy tới chỗ được hoàn tác).
- Đang ghép dở (marked): KHÔNG từ chối hết nữa. Chạy lệnh AI; nếu chữ của đoạn văn đang ghép bị đổi, hoặc
  vùng chọn người dùng sau khi dời không còn trỏ đúng chỗ cũ trong đoạn đó, thì `revert_since(mark)` về y như cũ (kể cả `turn`,
  `dirty`, `agent_sel`) và trả `BUSY_COMPOSING`. Kiểm `revert_since` không làm mất redo của người dùng khi bị
  từ chối; nếu có mất thì ghi rõ trong báo cáo.
- `clear_agent_selection()` khi tắt công tắc; `pub fn agent_caret()` và `agent_selection_rects()` để vẽ.

### 3. Lệnh cho AI
- `nghien.takeUserSelection` (qua `execute`): đặt `agent_sel` = vùng chọn người dùng, trả `{"text":…, "collapsed":bool}`.
- `file.save*`/`file.exportPdf`/`file.exportPng`: `path` tương đối được hiểu là nằm trong thư mục của agent
  (nối vào rồi vẫn để engine kiểm tra giam thư mục; `../` phải tiếp tục bị từ chối).
- Sửa `instructions`: AI có con trỏ riêng, không đụng vùng chọn người dùng; cách dùng `nghien.takeUserSelection`
  khi người dùng nói "đoạn tao đang chọn"; đường dẫn tương đối được phép. Bỏ câu "select_text đổi vùng chọn".

### 4. Cửa sổ
- Khi công tắc bật và có `agent_sel`: vẽ vùng chọn của AI màu tím nhạt, caret tím 2px kèm nhãn nhỏ "AI" phía
  trên. Không cuộn theo.
- Đổi tài liệu (`load`) thì tắt công tắc AI: quyền được cho với tài liệu cũ, không tự sang tài liệu mới.
- `choose_file`: nếu trong lúc hộp chọn file mở mà tài liệu đổi thêm (rev khác lúc mở hộp) thì hỏi lưu lại
  trước khi thay, không âm thầm bỏ.

## Test bắt buộc
- `track`: chèn trước/sau/tại con trỏ; xoá chứa con trỏ; Enter trước nó; gộp đoạn; dán 3 đoạn phía trên; xoá
  đoạn phía trên; con trỏ trong ô bảng khi thêm hàng phía trên / chèn đoạn trước bảng; NFD và emoji; story không còn.
- proptest: chuỗi sửa ngẫu nhiên, kết quả luôn hợp lệ (`clamp` không đổi nó) và không panic; sửa hoàn toàn ở
  đoạn khác thì con trỏ vẫn trước đúng chữ cũ.
- Xen kẽ: AI select "A", người dùng gõ từng chữ ở đoạn khác, AI type -> cả hai đúng chỗ, không mất chữ nào.
- Người dùng gõ ngay TRƯỚC đoạn AI đang chọn trong cùng đoạn văn -> AI vẫn thay đúng đoạn.
- Ghép dở + AI sửa đoạn khác -> chạy, commit xong chữ đúng chỗ; ghép dở + AI sửa đúng đoạn -> bị từ chối và
  tài liệu y nguyên.
- AI copy/paste không đổi clipboard người dùng. Lệnh AI lỗi không đổi con trỏ người dùng.
- visual.rs: ảnh có caret AI + caret người dùng cùng lúc; `load` tắt công tắc.
- `latency`: thêm lượt đo với `agent_sel` có mặt; không được chậm hơn đáng kể (báo số cả hai).
