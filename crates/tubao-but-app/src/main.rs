//! `tubao-but [FILE] [--quit-after SECONDS]`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tubao_but_app::Config;

fn rss_mb() -> u64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| s.trim().parse::<u64>().ok()).map_or(0, |kb| kb / 1024)
}

fn main() {
    let started = Instant::now();
    let mut file = None;
    let mut quit_after = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--quit-after" {
            quit_after = args.next().and_then(|s| s.to_str()?.parse::<u64>().ok());
        } else {
            file = Some(PathBuf::from(arg));
        }
    }
    let config = Config { file, data_dir: tubao_but_core::data_dir() };

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        tubao_but_app::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let options = tubao_but_app::window_options(None, cx);
        let opening = tubao_but_app::open_window(options, config, cx);
        cx.spawn(async move |cx| {
            let Some((window, editor)) = opening.await else {
                cx.update(|cx| cx.quit());
                return;
            };
            cx.update(|cx| cx.activate(true));
            let Some(seconds) = quit_after else { return };
            // For trying the app out: report when the first pages are on screen, then leave.
            let deadline = Instant::now() + Duration::from_secs(seconds);
            let mut shown = false;
            while Instant::now() < deadline {
                cx.background_executor().timer(Duration::from_millis(20)).await;
                let ready = window.update(cx, |_, window, cx| editor.update(cx, |e, _| e.pages_current(window.scale_factor())));
                if !shown && ready.unwrap_or(false) {
                    shown = true;
                    eprintln!("trang đầu hiện sau {} ms", started.elapsed().as_millis());
                }
            }
            cx.update(|cx| {
                let (pages, cached) = editor.update(cx, |e, _| (e.core.layout().pages.len(), e.cached_pages()));
                eprintln!("{pages} trang, giữ {cached} ảnh, RSS {} MB, đã hiện trang: {shown}", rss_mb());
                cx.quit();
            });
        })
        .detach();
    });
}
