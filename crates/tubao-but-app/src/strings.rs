//! Every text the window shows, in Vietnamese.

pub const OPEN: &str = "Mở";
pub const SAVE: &str = "Lưu";
pub const UNDO: &str = "Hoàn tác";
pub const REDO: &str = "Làm lại";
pub const BOLD: &str = "B";
pub const ITALIC: &str = "I";
pub const UNDERLINE: &str = "U";
pub const AGENT_SWITCH: &str = "Cho AI điều khiển";
pub const STOP_AGENT: &str = "Dừng AI";
pub const UNDO_AGENT: &str = "Hoàn tác lượt AI";
pub const UNTITLED: &str = "Chưa đặt tên";
pub const SUGGESTED_NAME: &str = "Văn bản.docx";

pub const ASK_SAVE: &str = "Lưu các thay đổi trước khi đóng tài liệu?";
pub const ASK_SAVE_DETAIL: &str = "Không lưu thì các thay đổi sẽ mất.";
pub const CANCEL: &str = "Huỷ";
pub const DISCARD: &str = "Không lưu";

pub const MENU_QUIT: &str = "Thoát";
pub const MENU_FILE: &str = "Tệp";
pub const MENU_EDIT: &str = "Sửa";
pub const MENU_CLOSE: &str = "Đóng cửa sổ";
pub const MENU_SELECT_ALL: &str = "Chọn tất cả";
pub const MENU_CUT: &str = "Cắt";
pub const MENU_COPY: &str = "Sao chép";
pub const MENU_PASTE: &str = "Dán";
pub const MENU_VIEW: &str = "Xem";
pub const ZOOM_IN: &str = "Phóng to";
pub const ZOOM_OUT: &str = "Thu nhỏ";
pub const ZOOM_ACTUAL: &str = "100%";
pub const FIT_WIDTH: &str = "Vừa chiều rộng";
/// The status bar's two zoom buttons.
pub const MINUS: &str = "−";
pub const PLUS: &str = "+";

pub const OPEN_WAITS: &str = "Trả lời hộp thoại xong, tệp vừa gửi sẽ được mở";
pub const OPEN_REFUSED: &str = "Đang chọn tệp trong hộp thoại; xong rồi hãy mở lại";
pub const OPENED_LAST_ONLY: &str = "Chỉ mở một tài liệu: đã chọn tệp cuối";

/// The name over the agent's caret.
pub const AGENT_CARET: &str = "AI";

pub const AGENT_ON: &str = "AI đang được phép điều khiển";
pub const AGENT_STOPPED: &str = "Đã dừng AI";

pub fn status(page: usize, pages: usize, words: usize, latency_ms: Option<f64>) -> String {
    let latency = latency_ms.map_or_else(|| "-".to_string(), |ms| format!("{ms:.0} ms"));
    format!("Trang {page}/{pages}   ·   {words} từ   ·   Độ trễ gõ {latency}")
}

pub fn percent(zoom: f32) -> String {
    format!("{:.0}%", zoom * 100.)
}

pub fn open_failed(why: &str) -> String {
    format!("Không mở được: {why}")
}

pub fn save_failed(why: &str) -> String {
    format!("Không lưu được: {why}")
}
