//! Time from a keystroke to the new image of the caret's page, along the path the window uses.
//!
//! `cargo run --release -p tubao-but-core --example latency -- FILE`

use std::process::Command;
use std::time::Instant;

use tubao_but_core::{EditorCore, PX_PER_PT, Pos, Selection};
use wordcraft_doc::StoryRef;

const KEYS: usize = 200;
/// 100% zoom on a Retina screen.
const SCALE: f32 = PX_PER_PT * 2.0;
/// Where the agent's caret is while the person types: nowhere (it never called), in another
/// paragraph, or in the one being typed in (the most work to move along).
const AGENT: [Option<&str>; 3] = [None, Some("đoạn khác"), Some("cùng đoạn")];
const SAMPLE: &str = "Cộng hòa xã hội chủ nghĩa Việt Nam, độc lập tự do hạnh phúc. ";

fn rss_mb() -> f64 {
    let out = Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    out.ok().and_then(|o| String::from_utf8(o.stdout).ok()).and_then(|s| s.trim().parse::<f64>().ok()).map_or(0.0, |kb| kb / 1024.0)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let i = ((sorted.len() as f64 * p).ceil() as usize).saturating_sub(1);
    sorted.get(i).copied().unwrap_or(0.0)
}

fn row(name: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    println!("  {name:<8} p50 {:7.2}  p95 {:7.2}  max {:7.2}", percentile(&ms, 0.5), percentile(&ms, 0.95), percentile(&ms, 1.0));
}

fn main() {
    let Some(file) = std::env::args().nth(1) else {
        eprintln!("usage: latency FILE");
        std::process::exit(2);
    };
    let agent_dir = std::env::temp_dir().join(format!("tubao-but-latency-{}", std::process::id()));
    println!("file {file}  (RSS before open {:.0} MB)", rss_mb());

    for (place, agent) in ["đầu", "giữa", "cuối"].into_iter().flat_map(|p| AGENT.map(|a| (p, a))) {
        let t = Instant::now();
        let mut core = EditorCore::open(std::path::Path::new(&file), &agent_dir).unwrap_or_else(|e| panic!("{e}"));
        let open = t.elapsed().as_secs_f64() * 1000.0;
        let t = Instant::now();
        let pages = core.layout().pages.len();
        let first_layout = t.elapsed().as_secs_f64() * 1000.0;

        let paths = core.session().doc.para_paths(StoryRef::Body);
        let index = match place {
            "đầu" => 0,
            "giữa" => paths.len() / 2,
            _ => paths.len() - 1,
        };
        // The nearest paragraph with text, so typing reflows real content.
        let path = paths[index..]
            .iter()
            .chain(paths[..index].iter().rev())
            .find(|p| core.session().doc.para(StoryRef::Body, p).is_some_and(|x| !x.text.is_empty()))
            .unwrap_or(&paths[index])
            .clone();
        let off = core.session().doc.para(StoryRef::Body, &path).map_or(0, |p| p.text.len());
        let pos = Pos::new(StoryRef::Body, path.clone(), off);
        if let Some(agent) = agent {
            let theirs = if agent == "cùng đoạn" {
                Pos::new(StoryRef::Body, path, 0)
            } else {
                let other = paths.iter().rev().find(|p| **p != pos.path).unwrap_or(&pos.path);
                Pos::new(StoryRef::Body, other.clone(), 0)
            };
            core.session_mut().set_selection(Selection::caret(theirs));
            core.agent_call("but.takeUserSelection", serde_json::json!({})).unwrap_or_else(|e| panic!("{e}"));
        }
        core.session_mut().set_selection(Selection::caret(pos));

        let (mut edits, mut layouts, mut rasters, mut totals) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut page = 0;
        for ch in SAMPLE.chars().cycle().take(KEYS) {
            let start = Instant::now();
            core.ime_replace_text(None, &ch.to_string());
            let edited = Instant::now();
            core.layout();
            page = core.caret().map_or(page, |c| c.page);
            let laid = Instant::now();
            let image = core.render_job(page, SCALE).run();
            let done = Instant::now();
            std::hint::black_box(&image);
            edits.push((edited - start).as_secs_f64() * 1000.0);
            layouts.push((laid - edited).as_secs_f64() * 1000.0);
            rasters.push((done - laid).as_secs_f64() * 1000.0);
            totals.push((done - start).as_secs_f64() * 1000.0);
        }
        println!(
            "{place}, con trỏ AI {}: {pages} trang, gõ ở trang {}, mở {open:.0} ms, layout đầu {first_layout:.0} ms, {KEYS} phím (ms)",
            agent.unwrap_or("không có"),
            page + 1
        );
        row("sửa", edits);
        row("layout", layouts);
        row("raster", rasters);
        row("tổng", totals);
        println!("  RSS {:.0} MB", rss_mb());
    }
    std::fs::remove_dir_all(&agent_dir).ok();
}
