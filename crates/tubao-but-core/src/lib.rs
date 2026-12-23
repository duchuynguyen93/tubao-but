//! The editor without a window: the engine session, the page cache, the input method bridge and
//! the agent bridge. Nothing here knows about GPUI.

pub mod agent;
pub mod bridge;
pub mod editor;
mod ime;
pub mod offsets;
pub mod render;
pub mod track;

pub use editor::EditorCore;
pub use render::{PX_PER_PT, PageCache, RenderJob, RenderedPage};
pub use tubao_but_mcp::{APP_NAME, data_dir, socket_path};
pub use wordcraft_doc::Pos;
pub use wordcraft_engine::Selection;
pub use wordcraft_layout::DocLayout;
pub use wordcraft_layout::hit::Caret;
