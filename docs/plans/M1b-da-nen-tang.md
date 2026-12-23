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

## Chốt cách làm (2026-12-23, thay cho mục "Việc" ở trên khi khác nhau)

### A. `tubao-but-mcp/src/platform.rs` (nơi DUY NHẤT có `cfg` theo hệ, trừ phím tắt và menu)
- Kênh agent: vẫn socket kiểu unix trên cả 3 hệ. Unix dùng `std::os::unix::net`, Windows dùng crate `uds_windows` 1.2 (đã có trong Cargo.lock, cùng
  API: connect, try_clone, shutdown, timeout, pair). Bỏ ý định named pipe: thêm mã mà không an toàn hơn; socket này chỉ nối được từ trong máy.
  Export `UnixStream`, `UnixListener`.
- `private_dir(path)`: tạo thư mục; unix đặt 0700. Windows: thư mục nằm trong `%LOCALAPPDATA%` nên thừa hưởng quyền chỉ người dùng đó, Administrators và
  SYSTEM; không tự đặt ACL. Ghi điều này vào comment và README.
- `private_file(path)`: unix 0600, Windows không làm gì.
- Xoá socket cũ: gọi thẳng `remove_file`, bỏ qua `NotFound`. KHÔNG dùng `exists()`: trên Windows socket là reparse point nên `exists()` có thể trả false.
- `data_dir()`: `TUBAO_BUT_HOME` trước. macOS như cũ; Windows `%LOCALAPPDATA%\TuBao\But`; Linux `$XDG_DATA_HOME` (chỉ nhận đường dẫn tuyệt đối) hoặc
  `~/.local/share`, rồi `TuBao/But`. Thiếu biến môi trường thì trả lỗi đọc được, không rơi về `/`.
  Hàm tính đường dẫn nhận biến môi trường qua tham số để test được cả 3 hệ ngay trên Mac.
- `documents_dir()`: macOS `~/Documents`; Windows `%USERPROFILE%\Documents`; Linux `XDG_DOCUMENTS_DIR` trong `user-dirs.dirs` nếu có, không thì `~/Documents`, không có thì `~`.
- `rss_mb()`: unix `ps`; Windows trả `None`, chỗ in ghi "không đo". Dùng chung cho main.rs và latency.rs.

### B. Phím tắt (`keys.rs`)
- `cmd-` thành `secondary-` cho mở, lưu, đóng, thoát, hoàn tác, B/I/U, chọn hết, sao chép, cắt, dán.
- macOS giữ nguyên phần di chuyển. Windows/Linux: `ctrl-left/right` theo từ, `ctrl-shift-left/right` chọn theo từ, `ctrl-home/end` đầu/cuối tài liệu (kèm shift),
  `ctrl-backspace` xoá từ, `ctrl-y` làm lại, `alt-f4` để hệ điều hành lo. Không gắn `alt-` nào ngoài macOS.
- Trên Windows AltGr = Ctrl+Alt: gõ ký tự bằng AltGr không được kích hoạt phím tắt.

### C. Font
- Engine đã tự thay (Liberation Serif, Carlito, ... ở `fonts/src/word.rs`), không sửa vendor.
- `marked_line`: dùng họ font engine thật sự chọn cho Times New Roman nếu hỏi được qua API công khai; không thì đặt `fallbacks` Liberation Serif, Tinos, Noto Serif, DejaVu Serif.
- Thông báo "tài liệu đang dùng font thay thế" để vòng sau.

### D. CI `.github/workflows/build.yml`
- Chỉ `windows-latest` và `ubuntu-24.04`. Repo private tính phút, macOS đắt nhất: Mac kiểm ở máy người dùng.
- Chạy khi push main, `workflow_dispatch`. `permissions: contents: read`. `concurrency` huỷ lượt cũ. `timeout-minutes: 60`. rust-cache.
- Bước: build `tubao-but-mcp`, test 3 crate, clippy `-D warnings`, build release app + mcp, đều `--locked`; artifact 14 ngày.
- Chạy app thật: `--quit-after 15` với `fixtures/01-cong-van.docx` (bản sao) và `TUBAO_BUT_HOME` tạm, bắt buộc log có "đã hiện trang: true", chụp màn hình thành artifact.
  Linux: Xvfb + mesa-vulkan-drivers (lavapipe) + fonts-liberation + fonts-crosextra-carlito. Windows: mẫu chụp ở `~/Code/Personal/timbre/.github/workflows/window-shots.yml` (chép sang, không tham chiếu).
- Danh sách gói apt ở `scripts/linux/apt-build.txt`, bắt đầu từ bản của `~/Code/Personal/assay`.

### Xong là
Mac: test cũ và mới, clippy, fmt, visual đều xanh, không đổi hành vi trên Mac. Windows và Linux: CI xanh, ảnh chụp có trang văn bản đúng dấu. CI không thay được
việc thử bộ gõ (EVKey, UniKey, ibus-bamboo, fcitx5) trên máy thật.
