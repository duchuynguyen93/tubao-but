# Nghiên (tên tạm)

Bản thử M0: soạn thảo Word trên macOS, giao diện GPUI, lõi là engine của WordCraft 0.21.0
(`vendor/wordcraft/`, xem `VENDORED.md`), gõ tiếng Việt, và cho AI agent sửa tài liệu đang mở qua MCP.

## Chạy

```sh
cargo build --release -p nghien-app -p nghien-mcp
./target/release/nghien fixtures/01-cong-van.docx
```

Cần Rust 1.100 trở lên. Lưu (`Cmd+S`) ghi đè đúng file đang mở; khi thử nên mở bản sao.

## Cho AI điều khiển

Công tắc **Cho AI điều khiển** mặc định tắt. Đăng ký MCP cho Claude Code (chạy một lần, sau khi build):

```sh
claude mcp add nghien -- /đường/dẫn/tuyệt/đối/tới/target/release/nghien-mcp
```

Mở app, bật công tắc, rồi mở phiên Claude Code (hoặc `/mcp` để kết nối lại).

- AI sửa đúng tài liệu đang mở, cửa sổ cập nhật ngay.
- **Hoàn tác lượt AI** lấy lại mọi thay đổi của AI kể từ lần cuối bạn tự sửa; bạn sửa tiếp thì nút tắt.
- **Dừng AI** đóng kết nối ngay, bật lại công tắc mới dùng được.
- AI chỉ đọc và ghi file trong `~/Library/Application Support/Nghien/agent-files`. AI lưu thì chỉ tạo bản sao.
- AI không được mở, đóng, đổi tài liệu, in, chạy macro, hoàn tác thay bạn.

## Đo và kiểm

```sh
cargo test -p nghien-core -p nghien-mcp
cargo build -p nghien-mcp          # test cửa sổ chạy chương trình này
cargo test -p nghien-app           # mở cửa sổ ngoài màn hình
NGHIEN_SHOTS_DIR=$PWD/docs/shots cargo test -p nghien-app --test visual
cargo run --release -p nghien-core --example latency -- fixtures/04-dai-120-trang.docx
```

## Giới hạn của bản thử

- Chữ đang ghép (bộ gõ macOS) được vẽ đè lên trang, chưa đẩy chữ phía sau, và dùng font Times New Roman
  cho mọi đoạn.
- AI và bạn dùng chung một vùng chọn: khi AI `select_text`, con trỏ của bạn nhảy theo. Đừng gõ cùng lúc
  AI đang sửa. Đang ghép dở một từ thì lệnh sửa của AI bị từ chối.
- Chỉ sửa được thân văn bản (chưa bấm vào đầu trang, chân trang, khung chữ). Chưa có thao tác chuột cho
  bảng và ảnh, chưa có thanh cuộn kéo được, chưa có thu phóng.
- Kiểm tra chính tả và AutoCorrect tắt (engine chỉ có cho tiếng Anh).
- Thoát từ Dock hoặc khi tắt máy không hỏi lưu; `Cmd+Q`, `Cmd+W` và nút đóng thì có.
- Chưa đóng gói `.app`, chưa hỗ trợ Windows, TCVN3, NĐ30.
