# Bút (bộ Tứ Bảo)

Bản thử M0: soạn thảo Word trên macOS, giao diện GPUI, lõi là engine của WordCraft 0.21.0
(`vendor/wordcraft/`, xem `VENDORED.md`), gõ tiếng Việt, và cho AI agent sửa tài liệu đang mở qua MCP.

## Chạy

```sh
cargo build --release -p tubao-but-app -p tubao-but-mcp
./target/release/tubao-but fixtures/01-cong-van.docx
```

Cần Rust 1.100 trở lên. Lưu (`Cmd+S`) ghi đè đúng file đang mở; khi thử nên mở bản sao.

## Cho AI điều khiển

Công tắc **Cho AI điều khiển** mặc định tắt. Đăng ký MCP cho Claude Code (chạy một lần, sau khi build):

```sh
claude mcp add tubao-but -- /đường/dẫn/tuyệt/đối/tới/target/release/tubao-but-mcp
```

Mở app, bật công tắc, rồi mở phiên Claude Code (hoặc `/mcp` để kết nối lại).

- AI sửa đúng tài liệu đang mở, cửa sổ cập nhật ngay.
- AI có con trỏ và vùng chọn riêng (màu tím, nhãn **AI**), clipboard riêng. Con trỏ của bạn đứng yên
  theo đúng chữ cũ khi AI sửa, và ngược lại, nên hai bên gõ cùng lúc được. Cửa sổ không cuộn theo AI.
- Muốn AI làm trên đoạn bạn đang chọn thì nói với nó ("đoạn tao đang chọn"); nó chạy
  `but.takeUserSelection`. Riêng lệnh đầu tiên khi AI chưa có con trỏ thì bắt đầu ngay sau chỗ bạn đang chọn.
- Đang ghép dở một từ mà lệnh của AI đụng tới đoạn đó thì lệnh bị từ chối; sửa chỗ khác thì vẫn chạy.
- Tắt công tắc hoặc mở tài liệu khác thì con trỏ AI mất; mở tài liệu khác cũng tắt luôn công tắc.
- **Hoàn tác lượt AI** lấy lại mọi thay đổi của AI kể từ lần cuối bạn tự sửa; bạn sửa tiếp thì nút tắt.
- **Dừng AI** đóng kết nối ngay, bật lại công tắc mới dùng được.
- AI chỉ đọc và ghi file trong `~/Library/Application Support/TuBao/But/agent-files` (đường dẫn tương đối
  khi lưu, xuất PDF/PNG là tính từ thư mục này). AI lưu thì chỉ tạo bản sao.
- AI không được mở, đóng, đổi tài liệu, in, chạy macro, hoàn tác thay bạn.

## Đo và kiểm

```sh
cargo test -p tubao-but-core -p tubao-but-mcp
cargo build -p tubao-but-mcp          # test cửa sổ chạy chương trình này
cargo test -p tubao-but-app           # mở cửa sổ ngoài màn hình
TUBAO_BUT_SHOTS_DIR=$PWD/docs/shots cargo test -p tubao-but-app --test visual
cargo run --release -p tubao-but-core --example latency -- fixtures/04-dai-120-trang.docx
```

## Giới hạn của bản thử

- Chữ đang ghép (bộ gõ macOS) được vẽ đè lên trang, chưa đẩy chữ phía sau, và dùng font Times New Roman
  cho mọi đoạn.
- Con trỏ được dời bằng cách so tài liệu trước và sau khi sửa. Khi một lệnh sửa nhiều chỗ cách xa nhau
  trong lúc thêm bớt đoạn (ví dụ thay tất cả), con trỏ nằm giữa các chỗ đó có thể dạt về đầu vùng sửa.
- `Cmd+Z` hoàn tác cả thay đổi của AI và đưa con trỏ tới chỗ được hoàn tác.
- Lệnh AI bị từ chối vì bạn đang ghép dở thì lịch sử **Làm lại** bị mất.
- Chỉ sửa được thân văn bản (chưa bấm vào đầu trang, chân trang, khung chữ). Chưa có thao tác chuột cho
  bảng và ảnh, chưa có thanh cuộn kéo được, chưa có thu phóng.
- Kiểm tra chính tả và AutoCorrect tắt (engine chỉ có cho tiếng Anh).
- Thoát từ Dock hoặc khi tắt máy không hỏi lưu; `Cmd+Q`, `Cmd+W` và nút đóng thì có.
- Chưa đóng gói `.app`, chưa hỗ trợ Windows, TCVN3, NĐ30.
