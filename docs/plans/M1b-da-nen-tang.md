# M1b: chạy trên Windows và Linux (làm ngay sau M1a)

> Viết khi app còn mang tên tạm "Nghiên" (`nghien-*`). Nay là **Bút**, `tubao-but-*`. Trong bộ Tứ Bảo, "Nghiên" là app bảng tính.

Yêu cầu của người dùng 2026-12-23: macOS, Windows, Linux là bắt buộc; Android/iOS là tương lai, có thì càng tốt.

## Hiện trạng (đã rà mã)
- Engine: Rust, bản gốc phát hành cho cả 3 hệ và web. Giao diện: gpui-kit có nhánh macOS, Windows, Linux.
- Chỉ chạy trên unix/macOS trong mã của mình:
  - `nghien-core/src/bridge.rs`, `nghien-mcp/src/lib.rs`: unix socket, quyền file 0700/0600.
  - `nghien-core/src/editor.rs` (`agent_roots`): PermissionsExt.
  - `nghien-mcp/src/lib.rs` (`data_dir`): `Library/Application Support`; `nghien-app/src/editor.rs`: `$HOME/Documents`.
  - `nghien-app/src/main.rs`, `examples/latency.rs`: đo RSS bằng `ps`.
  - `page_view.rs`: chữ đang ghép dùng cứng "Times New Roman". Linux thường không có font này.

## Việc
1. Crate/module `platform`: thư mục dữ liệu (macOS Application Support, Windows %LOCALAPPDATA%, Linux $XDG_DATA_HOME), thư mục Documents, kênh
   agent (unix socket / named pipe Windows với ACL chỉ người dùng hiện tại, chặn kết nối từ xa), quyền thư mục. Phần còn lại không có cfg.
2. Font: thiếu Times New Roman/Arial/Calibri thì dùng font cùng độ rộng chữ (Liberation, Carlito) để không lệch dòng; kiểm đủ dấu
   tiếng Việt và giấy phép trước khi đóng gói; báo người dùng khi tài liệu dùng font thay thế.
3. Bộ gõ: Windows (bộ gõ có sẵn, EVKey, UniKey), Linux (ibus-bamboo, fcitx5; X11 và Wayland). Phải thử tay trên máy thật.
4. Phím tắt Ctrl/Cmd, đường dẫn Windows, khoá file khi đang mở ở Word.
5. CI build + test cả 3 hệ. Cần remote GitHub: hỏi người dùng trước.

## Chừa đường cho mobile (không làm lúc này)
- `nghien-core` không phụ thuộc GPUI, không giả định có chuột/bàn phím/cửa sổ; kênh agent là tính năng tắt được.
- Mobile dùng lại lõi, giao diện viết riêng (Swift/Compose qua FFI), hoặc GPUI nếu lúc đó đủ chín: phải kiểm chứng.
