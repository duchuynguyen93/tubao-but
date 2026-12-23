# Nghiên M0: bản thử lõi WordCraft + GPUI + MCP

> Viết khi app còn mang tên tạm "Nghiên" (`nghien-*`). Nay là **Bút**, `tubao-but-*`. Trong bộ Tứ Bảo, "Nghiên" là app bảng tính.

"Nghiên" (nghiên mực) là tên tạm, đặt trong một hằng số `APP_NAME` để đổi dễ.

## Câu hỏi M0 phải trả lời
1. Engine WordCraft v0.21.0 (commit 261c6192) có chạy sạch trong app GPUI không kéo theo egui/winit không?
2. Độ trễ từ lúc nhận phím đến lúc có ảnh trang mới là bao nhiêu, trên công văn 1 trang và tài liệu 123 trang?
3. Gõ tiếng Việt kiểu marked text (bộ gõ macOS) và kiểu xoá-rồi-gõ-lại (EVKey, Unikey) có đúng không?
4. AI agent có sửa được tài liệu trong cửa sổ đang mở qua MCP không?

Ngoài phạm vi M0: ribbon, bảng/ảnh tương tác, Windows, TCVN3, NĐ30, thiết kế giao diện hoàn chỉnh, đóng gói.

## Kiến trúc
```
nghien/
  Cargo.toml            workspace; profile và [patch.crates-io] chép phần cần từ WordCraft
  vendor/wordcraft/     chép từ v0.21.0: geom doc fonts layout docx docbin formats render pdf engine mcp control-key
                        + LICENSE-MIT, LICENSE-APACHE, NOTICE, ATTRIBUTION.md, VENDORED.md (nguồn, commit, thay đổi)
                        KHÔNG chép ui-egui, validate, zotero, apps, xtask, docs/brand, logo
  crates/nghien-core/   không biết GPUI: EditorCore bọc Session, bộ nhớ đệm trang, cầu MCP, đo thời gian
  crates/nghien-app/    lib + main mỏng: cửa sổ GPUI
  crates/nghien-mcp/    binary stdio nhỏ, chỉ chuyển dòng JSON giữa stdio và socket của app
```
- Phụ thuộc git `craft-libs` giữ ghim đúng `rev` như WordCraft v0.21.0. Commit Cargo.lock.
- Không path dependency ra ngoài repo, không dùng chung target dir.
- gpui-kit 1.1.0 như Ferrule. Nếu xung đột phiên bản với engine thì báo lại, không tự hạ engine.
- `cargo tree` của nghien-app không được có egui, eframe, winit.

## Luồng dữ liệu
- `Session` sống ở luồng giao diện. Mọi thay đổi đi qua `Session::run` / `run_ime`.
- Sau mỗi thay đổi: `session.layout()` -> `Arc<DocLayout>`; tính lại caret, selection.
- Vẽ trang ở luồng nền: chụp `Document` (blocks là Arc nên rẻ) + `Arc<DocLayout>`, gọi `render_page`.
  Kết quả mang số `rev`; kết quả cũ hơn cái đang hiện thì bỏ. Trang đang gõ được ưu tiên trước.
- Đổi pixel RGBA premultiplied sang định dạng RenderImage của GPUI (BGRA) đúng cách; ảnh cũ phải được giải phóng khỏi atlas.
- Chỉ giữ ảnh các trang đang thấy và một trang đệm mỗi phía. Tài liệu 123 trang không được giữ 123 ảnh.
- Caret, vùng chọn và chữ đang ghép (marked text) vẽ bằng GPUI đè lên ảnh trang.
- Khi ảnh trang chưa kịp: hiện ảnh cũ, không chớp trắng.

## Giao diện M0
Tối giản: thanh trên (Mở, Lưu, Hoàn tác, Làm lại, B/I/U, công tắc "Cho AI điều khiển", nút "Dừng AI"),
vùng trang cuộn ở giữa, thanh dưới (trang x/y, số từ, độ trễ gõ ms gần nhất). Chuỗi tiếng Việt gom một file.
Phím: Cmd+O/S/Z/Shift+Z/B/I/U/A/C/X/V, mũi tên + Shift, Home/End, chuột bấm/kéo/bấm đúp.
Đóng cửa sổ khi chưa lưu phải hỏi. Lưu phải ghi file tạm rồi đổi tên (kiểm engine đã làm vậy chưa).

## Nhập tiếng Việt
- Cài `EntityInputHandler`. Tham khảo `ferrule/crates/ferrule-app/src/terminal_view.rs` (chỉ đọc).
- Offset của macOS là UTF-16, engine là byte UTF-8: có hàm đổi riêng và test riêng, gồm chữ NFD và emoji.
- Marked text không đi vào undo từng ký tự; commit một lần. Huỷ (Esc) không để lại rác.
- Trả `bounds_for_range` đúng chỗ caret để cửa sổ gợi ý của bộ gõ nằm đúng.

## MCP
- App mở unix socket trong `~/Library/Application Support/Nghien/agent.sock`, thư mục 0700, socket 0600. Mặc định TẮT; chỉ mở khi bật công tắc.
- App dùng `wordcraft_mcp::Server` với `Backend` riêng: mỗi lệnh gửi qua kênh sang luồng giao diện, chạy trên Session đang mở, chờ trả lời có timeout.
- Đọc/ghi file của agent bị giới hạn bằng `file_access::confine` vào thư mục agent. Lệnh `file.*` không được thoát ra ngoài.
- `nghien-mcp`: nếu app chưa mở hoặc công tắc tắt thì trả lỗi MCP rõ ràng, không treo.
- "Dừng AI": từ chối mọi lệnh tiếp theo cho tới khi bật lại, và đóng kết nối đang có.
- Mỗi lượt lệnh của agent: ghi `undo_mark` lúc đầu. Nút "Hoàn tác lượt AI" chỉ bật khi người dùng chưa sửa gì sau đó, để không xoá mất chữ của người dùng.
- Agent sửa thì cửa sổ cập nhật ngay, và cuộn không bị giật nếu người dùng đang gõ chỗ khác.

## Đo và kiểm
- `cargo run --release -p nghien-core --example latency -- FILE`: gõ 200 ký tự ở đầu, giữa, cuối; in p50/p95/max cho layout, raster, tổng; và RAM.
- Mục tiêu: tổng p95 dưới 16 ms ở công văn; 123 trang dưới 33 ms. Không đạt thì báo số thật, không chỉnh mục tiêu.
- Test nghien-core: đổi offset, IME, undo theo lượt agent, đệm trang bỏ kết quả cũ, confine.
- Test ảnh cửa sổ thật (mẫu: `ferrule/crates/ferrule-app/tests/visual.rs`): mở mẫu 01, gõ, chụp PNG.
- Test đầu-cuối: chạy app, `nghien-mcp` mở phiên, `select_text` + `type_text`, xác nhận Session đổi và ảnh đổi.
- File thử chép từ `~/Code/Personal/office-bench/samples` vào `fixtures/`.
