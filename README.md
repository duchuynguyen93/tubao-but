# Bút (bộ Tứ Bảo)

Bản thử M0: soạn thảo Word trên macOS, Windows và Linux, giao diện GPUI, lõi là engine của WordCraft 0.21.0
(`vendor/wordcraft/`, xem `VENDORED.md`), gõ tiếng Việt, và cho AI agent sửa tài liệu đang mở qua MCP.

## Cài từ gói

Gói cài do workflow `build` tạo (Windows, Linux; tải ở mục Artifacts của lần chạy) hoặc tự build bằng script
(macOS). Chưa có bản phát hành. Các gói **chưa được ký** bằng chứng chỉ, nên hệ điều hành sẽ cảnh báo.

| Hệ | Gói | Cài | `tubao-but-mcp` sau khi cài |
| --- | --- | --- | --- |
| macOS 12+, chip Apple | `TuBaoBut-<phiên bản>-macos-arm64.dmg`, tạo bằng `scripts/package-macos.sh` | kéo **Tứ Bảo Bút** vào Applications | `/Applications/Tứ Bảo Bút.app/Contents/MacOS/tubao-but-mcp` |
| Windows x64 | `TuBaoBut-<phiên bản>-windows-x64-setup.exe` | chạy file, không cần quyền quản trị | `%LOCALAPPDATA%\Programs\TuBaoBut\tubao-but-mcp.exe` |
| Ubuntu 24.04+ amd64 | `tubao-but_<phiên bản>_amd64.deb` | `sudo apt-get install ./tubao-but_<phiên bản>_amd64.deb` | `/usr/bin/tubao-but-mcp` |

- macOS: app chỉ ký ad-hoc, không notarize, nên Gatekeeper chặn lần mở đầu. Mở thử một lần, rồi vào
  **Cài đặt hệ thống > Quyền riêng tư & Bảo mật** và bấm **Vẫn mở** (Open Anyway).
- Windows: SmartScreen báo "Windows protected your PC"; bấm **More info** rồi **Run anyway**.
- Cả ba gói thêm app vào **Mở bằng** (Open With) của file `.docx` và không đổi app mặc định. App chỉ mở một
  tài liệu: mở nhiều file cùng lúc trên macOS thì chỉ file cuối được mở.

## Chạy từ mã nguồn

```sh
cargo build --release -p tubao-but-app -p tubao-but-mcp
./target/release/tubao-but fixtures/01-cong-van.docx
```

Cần Rust 1.100 trở lên. Lưu (`Cmd+S`, trên Windows/Linux là `Ctrl+S`) ghi đè đúng file đang mở; khi thử
nên mở bản sao. Trong README này, `Cmd` đọc là `Ctrl` trên Windows/Linux; riêng làm lại ở đó là `Ctrl+Y`.

### Windows và Linux

Cùng lệnh build như trên (Windows: chương trình là `tubao-but.exe` và `tubao-but-mcp.exe`, cần MSVC Build
Tools). Trên Ubuntu cài trước các gói trong `scripts/linux/apt-build.txt`:

```sh
sudo apt-get install $(cat scripts/linux/apt-build.txt)
sudo apt-get install fonts-liberation fonts-crosextra-carlito   # cùng độ rộng chữ với Times New Roman, Arial, Calibri
```

Hai hệ này mới có workflow build và chạy thử (`.github/workflows/build.yml`), và chưa thử bộ gõ (EVKey,
UniKey, ibus-bamboo, fcitx5) trên máy thật.

## Thu phóng và cuộn

Phóng từ 25% tới 400%: `Cmd +` (hoặc `Cmd =`), `Cmd -`, `Cmd 0` về 100%, `Cmd` + lăn chuột, chụm hai ngón, hoặc
các nút ở thanh trạng thái (**Vừa chiều rộng** đặt một lần theo cửa sổ hiện tại). `Shift` + lăn để cuộn ngang.
Thanh cuộn kéo được; bấm vào rãnh thì nhảy một khung nhìn.

## Thư mục dữ liệu

Chứa socket cho AI và thư mục `agent-files`:

| Hệ | Thư mục |
| --- | --- |
| macOS | `~/Library/Application Support/TuBao/But` |
| Windows | `%LOCALAPPDATA%\TuBao\But` |
| Linux | `$XDG_DATA_HOME/TuBao/But` (nếu là đường dẫn tuyệt đối), không thì `~/.local/share/TuBao/But` |

Biến `TUBAO_BUT_HOME` đổi chỗ thư mục này. Trên macOS và Linux app đặt quyền 0700 cho thư mục và 0600 cho
socket. Trên Windows app không tự đặt ACL: thư mục thừa hưởng quyền của `%LOCALAPPDATA%`, tức là chỉ tài
khoản đó, Administrators và SYSTEM. Nếu đổi sang thư mục khác bằng `TUBAO_BUT_HOME` thì quyền là của thư mục đó.

## Cho AI điều khiển

Công tắc **Cho AI điều khiển** mặc định tắt. Đăng ký MCP cho Claude Code (chạy một lần, sau khi build):

```sh
claude mcp add tubao-but -- /đường/dẫn/tuyệt/đối/tới/target/release/tubao-but-mcp
```

Bản cài từ gói thì dùng đường dẫn `tubao-but-mcp` ở bảng trên (đặt trong ngoặc kép nếu có dấu cách), không cần
build.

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
- AI chỉ đọc và ghi file trong `agent-files` của thư mục dữ liệu (xem trên; đường dẫn tương đối khi lưu,
  xuất PDF/PNG là tính từ thư mục này). AI lưu thì chỉ tạo bản sao.
- AI không được mở, đóng, đổi tài liệu, in, chạy macro, hoàn tác thay bạn.

## Đo và kiểm

```sh
cargo test -p tubao-but-core -p tubao-but-mcp
cargo build -p tubao-but-mcp          # test cửa sổ chạy chương trình này
cargo test -p tubao-but-app           # test cửa sổ, chỉ chạy trên macOS; hệ khác in BỎ QUA
TUBAO_BUT_SHOTS_DIR=$PWD/docs/shots cargo test -p tubao-but-app --test visual
cargo run --release -p tubao-but-core --example latency -- fixtures/04-dai-120-trang.docx
```

## Giới hạn của bản thử

- Con trỏ được dời bằng cách so tài liệu trước và sau khi sửa. Khi một lệnh sửa nhiều chỗ cách xa nhau
  trong lúc thêm bớt đoạn (ví dụ thay tất cả), con trỏ nằm giữa các chỗ đó có thể dạt về đầu vùng sửa.
- `Cmd+Z` hoàn tác cả thay đổi của AI và đưa con trỏ tới chỗ được hoàn tác.
- Lệnh AI bị từ chối vì bạn đang ghép dở thì lịch sử **Làm lại** bị mất.
- Chỉ sửa được thân văn bản (chưa bấm vào đầu trang, chân trang, khung chữ). Chưa có thao tác chuột cho
  bảng và ảnh.
- Kiểm tra chính tả và AutoCorrect tắt (engine chỉ có cho tiếng Anh).
- Thoát từ Dock (macOS) hoặc khi tắt máy không hỏi lưu; `Cmd+Q`, `Cmd+W` và nút đóng thì có.
- Gói cài chưa ký, chưa có bản phát hành; chưa hỗ trợ TCVN3, NĐ30.
- Windows và Linux chưa có thanh menu; dùng nút trên thanh công cụ và phím tắt.
