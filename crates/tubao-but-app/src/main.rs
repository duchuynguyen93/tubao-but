//! `tubao-but [FILE] [--quit-after SECONDS]`

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tubao_but_app::{Config, file_url_path};

fn rss() -> String {
    tubao_but_mcp::platform::rss_mb().map_or_else(|| "không đo".into(), |mb| format!("{} MB", mb as u64))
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
    let data_dir = tubao_but_core::data_dir().unwrap_or_else(|why| {
        eprintln!("{why}");
        std::process::exit(1);
    });

    // Documents opened from Finder. macOS may deliver the first one before `run` calls us back, so
    // the handler is in place before that and only queues.
    let (urls, opened) = async_channel::unbounded::<Vec<String>>();
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.on_open_urls(move |batch| {
        urls.try_send(batch).ok();
    });

    app.run(move |cx| {
        // What was sent to start the app. A file on the command line wins over it.
        let mut first = Vec::new();
        while let Ok(batch) = opened.try_recv() {
            first.extend(batch.iter().filter_map(|u| file_url_path(u)));
        }
        let mut several = false;
        if file.is_none() {
            file = first.pop();
            several = !first.is_empty();
        }
        let config = Config { file, data_dir };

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
            if several {
                cx.update(|cx| editor.update(cx, |e, cx| e.notice_one_document(cx)));
            }
            cx.spawn({
                let editor = editor.clone();
                async move |cx| {
                    while let Ok(batch) = opened.recv().await {
                        let paths: Vec<_> = batch.iter().filter_map(|u| file_url_path(u)).collect();
                        if paths.is_empty() {
                            continue;
                        }
                        let shown = window.update(cx, |_, window, cx| {
                            window.activate_window();
                            cx.activate(true);
                            editor.update(cx, |e, cx| e.open_files(paths, window, cx));
                        });
                        if shown.is_err() {
                            break;
                        }
                    }
                }
            })
            .detach();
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
                eprintln!("{pages} trang, giữ {cached} ảnh, RSS {}, đã hiện trang: {shown}", rss());
                cx.quit();
            });
        })
        .detach();
    });
}
