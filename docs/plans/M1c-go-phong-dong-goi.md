# M1c: chữ đang ghép, thanh cuộn + thu phóng, đóng gói

Ba phần làm **lần lượt** (phần 1 và 2 cùng sửa `page_view.rs`, `editor.rs`). Mỗi phần một commit.

Luật chung: `nice -n 10`, cargo `-j 4`, mỗi lúc một cargo; không thêm dependency ngoài những cái ghi ở đây;
chuỗi hiện lên cửa sổ nằm trong `strings.rs` (tiếng Việt); comment và commit tiếng Anh như phần còn lại;
`unsafe` bị cấm; không ghi email, tên thật hay đường dẫn thư mục nhà vào repo (repo công khai).

## Phần 1. Chữ đang ghép nằm trong dòng, đúng font

Hiện chữ đang ghép vẽ đè lên trang bằng Times New Roman. Sửa: **tài liệu vẫn không đổi**, chỉ thứ được
*hiện* là bản xem trước có chữ đó.

### Lõi (`tubao-but-core`)

- `Session::preview_layout("text.insert", params)` (đã có trong engine) chạy lệnh trên bản sao rồi trả
  `(Document, Selection, Arc<DocLayout>)`. Params y hệt nhánh có chữ của `insert_at_selection`; tách hàm chung.
- Vá engine: `preview_layout` chưa chép định dạng đang chờ (Cmd+B rồi gõ). Thêm `copy.pending` và
  `copy.pending_at`; test trong `engine/src/tests.rs` cạnh các test `preview_layout_*`; ghi vào `VENDORED.md`.
- `EditorCore` giữ `preview: Option<Preview>` gồm khoá `(rev, sel, chữ)` và kết quả. Kết quả có thể là
  "engine từ chối" (vùng khoá): cũng nhớ lại để không thử mỗi khung hình; khi đó hiện bản thật.
  Xoá khi hết ghép. KHÔNG tính lại khi khoá không đổi: `layout()` được gọi nhiều lần mỗi khung, và `Arc` mới
  là epoch mới.
- Một chỗ duy nhất trả "thứ đang hiện" (doc, sel, layout). `layout()`, `epoch()`, `render_job()`, `caret()`,
  `selection_rects()`, `agent_caret()`, `agent_selection_rects()` đi qua đó. Layout xem trước luôn đi với doc
  xem trước.
- Đang ghép thì `selection_rects()` trả rỗng (vùng chọn đã bị thay trong bản xem trước).
- Chữ ghép nằm ở `focus.off - len .. focus.off` của bản xem trước (không dùng vị trí đầu vùng chọn: bật theo dõi
  thay đổi thì chữ cũ vẫn còn đó). `caret()` khi ghép = chỗ con trỏ của bộ gõ bên trong chữ ghép
  (`Composition::selected.end`, UTF-16 sang byte).
- Vị trí của AI trong tài liệu thật được dời sang bản xem trước bằng `track::track_selection_near(thật, xem
  trước, agent_sel, Some(&sel))` chỉ để vẽ; `agent_sel` không đổi.
- Mới: `marked_rects()` (trang, khung) để gạch chân, và `marked_caret(utf16)` cho `bounds_for_range`.
- `hit`/`click`, copy, lưu... vẫn chốt chữ ghép trước như cũ. Sửa của AI khi đang ghép: rev đổi thì bản xem
  trước tự tính lại; bị từ chối như cũ.

### Cửa sổ

- Bỏ `marked_line`, `serif_family`, `SERIFS` và phần vẽ đè. Vẽ gạch chân 1 px dưới `marked_rects()`.
- `bounds_for_range` dùng `marked_caret`.

### Test

- Lõi: doc xem trước bằng doc sau khi chốt (đoạn giữa dòng, đè lên vùng chọn, đè lên vùng chọn qua hai đoạn);
  chữ phía sau dịch sang phải khi ghép giữa dòng; Cmd+B rồi ghép thì run in đậm; `epoch()` đứng yên khi gọi lại
  nhiều lần và khi ghép không đổi; huỷ ghép thì layout và undo trở lại như cũ; con trỏ AI cùng đoạn phía sau
  được vẽ dịch theo mà `agent_sel` không đổi; ghép có emoji và dấu tách rời.
- `examples/latency.rs`: thêm một ca gõ bằng cách ghép (t, ti, tiê, tiến, tiếng rồi chốt).
- `visual.rs`: ghép **giữa dòng** trong đoạn cỡ chữ/kiểu khác (tiêu đề đậm), ảnh `10-ghep-giua-dong`; ảnh `02` giữ.

## Phần 2. Thanh cuộn và thu phóng

- `Editor.zoom: f32`, 0,25 tới 4,0, mặc định 1. Mọi chỗ dùng `PX_PER_PT` trong `page_view.rs` (`page_rects`,
  `on_page`, `page_at`, `device_scale`) nhân với zoom. GAP không nhân.
- Tỉ lệ raster có trần theo từng trang: ảnh không quá 20 triệu điểm ảnh; vượt thì raster ở trần và phóng khi vẽ.
  `prepare` và `pages_current` phải dùng chung một hàm tính tỉ lệ. Trang trong tài liệu có thể khác cỡ.
- Phím: `cmd/ctrl` với `=`, `+` (bàn phím cần shift), `-`, `0` (về 100%). Nấc: 25 50 75 90 100 110 125 150 175
  200 250 300 400. Ctrl (macOS: Cmd) + lăn chuột và chụm hai ngón: phóng liên tục.
- Neo: lăn/chụm giữ điểm dưới con trỏ chuột đứng yên; phím và nút giữ giữa khung nhìn.
- Thanh trạng thái, bên phải: `−`, `100%` (bấm về 100%), `+`, `Vừa chiều rộng`. Menu "Xem" với các mục đó.
- Mở tài liệu khác giữ nguyên zoom.
- Thanh cuộn dọc và ngang (ngang chỉ khi trang rộng hơn khung). Vùng bấm 14 px, thanh vẽ 6 px, 9 px khi rê hoặc
  kéo. Kéo nút theo chuột đúng chỗ nắm; bấm rãnh thì nhảy một khung nhìn. Bấm vào thanh cuộn KHÔNG
  được đi qua `edit()`: không chốt chữ ghép, không dời con trỏ, không đặt `follow_caret`. Con trỏ chuột là mũi tên.
- Hàm hình học thanh cuộn (nút ở đâu, kéo tới đâu là cuộn bao nhiêu) là hàm thuần, có unit test chạy cả 3 hệ.
- `visual.rs`: kéo nút xuống cuối tài liệu 123 trang thì thấy trang cuối và con trỏ soạn thảo không đổi; bấm chuột
  ở 150% và 50% trúng đúng chữ; neo zoom; ảnh `11-phong-150`, `12-thu-50`, `13-keo-thanh-cuon`; vẫn giữ ít ảnh.

## Phần 3. Đóng gói

- Icon: `crates/tubao-but-app/assets/icon/` (svg gốc, png 1024, ico). Không dùng nhãn hiệu của Microsoft hay WordCraft.
- macOS: `scripts/package-macos.sh` ra `dist/Tứ Bảo Bút.app` và dmg, chỉ arm64, ký ad-hoc. Trong bundle có cả `tubao-but-mcp`.
- Mở file từ Finder: `Application::on_open_urls` đăng ký **trước** `run`, đẩy đường dẫn `file://` (giải mã %) vào kênh;
  file tới trước khi cửa sổ mở thì là file đầu tiên, tới sau thì mở trong cửa sổ hiện có qua đúng luồng hỏi lưu.
  Khai kiểu `.docx`, `LSHandlerRank` = Alternate (không giành Word).
- Windows: `windows_subsystem = "windows"` cho bản release; `installer/but.iss` (Inno Setup, cài theo người dùng, AppId
  cố định); thêm "Mở bằng" cho `.docx`, không đổi app mặc định; nhúng icon bằng `winresource`.
- Linux: `scripts/package-linux.sh` ra `.deb`, `.desktop` với MimeType docx.
- CI: build gói, **cài gói**, chạy `window-shot` trên bản đã cài, log vẫn phải có "đã hiện trang: true". Gói chỉ là
  artifact, không tag, không Release (tên Tứ Bảo chưa tra trùng).
- README: cài từ gói, đường dẫn `tubao-but-mcp` trong mỗi gói, cảnh báo app chưa ký.
