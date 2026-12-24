//! The window over [`tubao_but_core`].

mod actions;
pub mod editor;
mod geometry;
pub mod keys;
mod open_urls;
mod page_view;
pub mod strings;

use std::path::PathBuf;

use gpui_kit::{App, AppContext as _, Bounds, Entity, Pixels, Task, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use tubao_but_core::APP_NAME;

pub use editor::Editor;
pub use open_urls::file_url_path;

/// What the window starts with.
pub struct Config {
    pub file: Option<PathBuf>,
    pub data_dir: PathBuf,
}

/// Components, shortcuts and menus.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    keys::bind(cx);
}

/// The window's options; `bounds` places it (tests put it off screen), else it is centred.
pub fn window_options(bounds: Option<Bounds<Pixels>>, cx: &mut App) -> WindowOptions {
    let bounds = bounds.unwrap_or_else(|| {
        let wanted = size(px(1100.), px(820.));
        // The system adds the title bar and borders around this; on a small screen they need room too.
        let fits = cx.primary_display().map_or(wanted, |d| wanted.min(&(d.visible_bounds().size - size(px(32.), px(72.)))));
        Bounds::centered(None, fits, cx)
    });
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // Ties the window to the Linux desktop entry, for its icon.
        app_id: Some("tubao-but".into()),
        titlebar: Some(TitlebarOptions { title: Some(APP_NAME.into()), ..Default::default() }),
        ..Default::default()
    }
}

pub fn open_window(options: WindowOptions, config: Config, cx: &mut App) -> Task<Option<(gpui_kit::AnyWindowHandle, Entity<Editor>)>> {
    let opening = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| Editor::new(config.data_dir, config.file.as_deref(), window, cx)));
    cx.foreground_executor().spawn(async move { opening.await.map_err(|e| log::error!("window: {e}")).ok() })
}
