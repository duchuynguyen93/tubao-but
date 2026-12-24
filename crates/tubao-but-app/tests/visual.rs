//! The real window, rendered off screen by GPUI's Metal renderer, driven like a person and like an
//! agent (through the built `tubao-but-mcp` binary). Screenshots go to `$TUBAO_BUT_SHOTS_DIR`, by default
//! `tubao-but-shots` next to the test binary.
//!
//! `harness = false`: AppKit only works on the main thread.

#[cfg(target_os = "macos")]
mod mac {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use gpui_kit::{
        AnyWindowHandle, Bounds, Context, Entity, EntityInputHandler as _, Modifiers, MouseButton, MouseDownEvent, VisualTestAppContext, Window,
        point, px, size,
    };
    use serde_json::{Value, json};
    use tubao_but_app::{Config, Editor};

    /// The profile folder (`target/debug`): the nearest ancestor of the test binary that holds the
    /// relay (where Cargo puts test binaries depends on its version).
    fn binary_dir() -> PathBuf {
        let exe = std::env::current_exe().expect("test binary");
        let found = exe.ancestors().skip(1).find(|d| d.join("tubao-but-mcp").is_file());
        found.expect("tubao-but-mcp missing: run `cargo build -p tubao-but-mcp` first").to_path_buf()
    }

    fn shots_dir() -> PathBuf {
        let dir = std::env::var_os("TUBAO_BUT_SHOTS_DIR").map_or_else(|| binary_dir().join("tubao-but-shots"), PathBuf::from);
        std::fs::create_dir_all(&dir).expect("shots dir");
        dir
    }

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
    }

    struct Scene {
        cx: VisualTestAppContext,
        window: AnyWindowHandle,
        editor: Entity<Editor>,
    }

    impl Scene {
        fn start(file: PathBuf, data_dir: PathBuf) -> Self {
            let mut cx = VisualTestAppContext::with_asset_source(gpui_kit::platform::current_platform(false), Arc::new(gpui_kit::assets::Assets));
            cx.update(tubao_but_app::init);
            let bounds = Bounds { origin: point(px(-10000.), px(-10000.)), size: size(px(1100.), px(820.)) };
            let opening = cx.update(|cx| {
                let options = gpui_kit::WindowOptions { focus: false, ..tubao_but_app::window_options(Some(bounds), cx) };
                tubao_but_app::open_window(options, Config { file: Some(file), data_dir }, cx)
            });
            let (window, editor) = cx.foreground_executor().block_test(opening).expect("window");
            let mut scene = Self { cx, window, editor };
            scene.settle();
            scene
        }

        fn update<R>(&mut self, f: impl FnOnce(&mut Editor, &mut Window, &mut Context<Editor>) -> R) -> R {
            let editor = self.editor.clone();
            let out = self.cx.update_window(self.window, |_, window, cx| editor.update(cx, |e, cx| f(e, window, cx))).expect("window");
            self.cx.run_until_parked();
            out
        }

        fn frame(&mut self) {
            self.cx.run_until_parked();
            self.cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx)).expect("draw");
            self.cx.run_until_parked();
        }

        /// Draw until every page in view shows the current layout.
        fn settle(&mut self) {
            let start = Instant::now();
            loop {
                self.frame();
                let editor = self.editor.clone();
                let ready = self
                    .cx
                    .update_window(self.window, |_, window, cx| editor.update(cx, |e, _| e.pages_current(window.scale_factor())))
                    .expect("window");
                if ready {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(30), "the pages never rendered");
                std::thread::sleep(Duration::from_millis(2));
            }
            self.frame();
        }

        fn keys(&mut self, keys: &str) {
            self.cx.simulate_keystrokes(self.window, keys);
            self.frame();
        }

        fn shot(&mut self, name: &str) -> Vec<u8> {
            self.settle();
            let image = self.cx.capture_screenshot(self.window).expect("capture");
            let path = shots_dir().join(format!("{name}.png"));
            image.save(&path).expect("png");
            eprintln!("shot {} ({}x{})", path.display(), image.width(), image.height());
            // No page may paint over the bars: the gap between buttons stays the bar's colour at any
            // scroll position (physical pixels, left of the centred page's right edge).
            let bar = *image.get_pixel(image.width() / 2, 4);
            assert_eq!(bar, *image.get_pixel(4, 4), "the toolbar was painted over");
            let status_y = image.height() - 6;
            assert_eq!(*image.get_pixel(image.width() / 2, status_y), *image.get_pixel(4, status_y), "the status bar was painted over");
            image.into_raw()
        }

        /// The text of the document's last paragraph.
        fn last_line(&mut self) -> String {
            self.update(|e, _, _| {
                let doc = &e.core.session().doc;
                let path = doc.para_paths(Default::default()).pop().expect("paragraph");
                doc.para(Default::default(), &path).map(|p| p.text.clone()).unwrap_or_default()
            })
        }

        fn text(&mut self) -> String {
            self.update(|e, _, _| {
                let s = e.core.session();
                s.doc.para_at(&s.sel.focus).map(|p| p.text.clone()).unwrap_or_default()
            })
        }
    }

    /// An MCP client talking to the real `tubao-but-mcp` process.
    struct Agent {
        child: Child,
        stdin: ChildStdin,
        lines: Receiver<String>,
        id: u64,
    }

    impl Agent {
        fn start(data_dir: &Path) -> Self {
            let bin = binary_dir().join("tubao-but-mcp");
            let mut child =
                Command::new(bin).env("TUBAO_BUT_HOME", data_dir).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("tubao-but-mcp");
            let stdin = child.stdin.take().expect("stdin");
            let stdout = child.stdout.take().expect("stdout");
            let (tx, lines) = channel();
            std::thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    if line.map(|l| tx.send(l)).is_err() {
                        break;
                    }
                }
            });
            Self { child, stdin, lines, id: 0 }
        }

        /// Send one request and let the app run until the reply is back.
        fn request(&mut self, scene: &mut Scene, method: &str, params: Value) -> Value {
            self.id += 1;
            writeln!(self.stdin, "{}", json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params})).expect("write");
            let start = Instant::now();
            loop {
                scene.cx.run_until_parked();
                if let Ok(line) = self.lines.try_recv() {
                    return serde_json::from_str(&line).expect("json");
                }
                assert!(start.elapsed() < Duration::from_secs(30), "no reply to {method}");
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn tool(&mut self, scene: &mut Scene, name: &str, args: Value) -> Value {
            let reply = self.request(scene, "tools/call", json!({"name": name, "arguments": args}));
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            reply["result"].clone()
        }
    }

    impl Drop for Agent {
        fn drop(&mut self) {
            self.child.kill().ok();
            self.child.wait().ok();
        }
    }

    pub fn run() {
        let dir = tempfile::tempdir().expect("temp");
        let data = dir.path().join("data");
        let original = fixture("01-cong-van.docx");
        let copy = dir.path().join("cong-van.docx");
        std::fs::copy(&original, &copy).expect("copy");

        let mut scene = Scene::start(copy.clone(), data.clone());
        assert_eq!(scene.update(|e, _, _| e.core.layout().pages.len()), 1);
        scene.shot("01-mo-cong-van");
        composing_mid_line(&mut scene);

        // A new line at the end, typed as an input method would: keys, then a composition.
        scene.keys("cmd-down enter");
        scene.update(|e, w, cx| {
            for part in ["G", "õ", " ", "t", "h", "ử", ":", " "] {
                e.replace_text_in_range(None, part, w, cx);
            }
            e.replace_and_mark_text_in_range(None, "tiếng Việt đang ghép", None, w, cx);
        });
        assert_eq!(scene.text(), "Gõ thử: ", "marked text stays out of the document");
        let at = scene.update(|e, w, cx| {
            let marked = e.marked_text_range(w, cx).expect("marked");
            assert_eq!(marked, 8..28);
            e.bounds_for_range(marked, Bounds::default(), w, cx)
        });
        assert!(at.is_some_and(|b| b.origin.y > px(40.) && b.origin.y < px(820.)), "candidate window at the caret: {at:?}");
        scene.shot("02-dang-ghep");
        scene.update(|e, w, cx| e.replace_text_in_range(None, "tiếng Việt", w, cx));
        assert_eq!(scene.text(), "Gõ thử: tiếng Việt");
        // Delete and retype, the EVKey way, then a key from the keyboard path.
        scene.keys("backspace backspace");
        scene.update(|e, w, cx| e.replace_text_in_range(None, "ệt!", w, cx));
        scene.cx.simulate_input(scene.window, " ok");
        assert_eq!(scene.text(), "Gõ thử: tiếng Việt! ok");

        // A lone control character from the input system leaves a selection alone.
        scene.keys("shift-left");
        scene.update(|e, w, cx| e.replace_text_in_range(None, "\u{1b}", w, cx));
        assert_eq!(scene.text(), "Gõ thử: tiếng Việt! ok");
        scene.keys("right");

        mouse(&mut scene);

        // Select to the start of the line and embolden.
        scene.keys("shift-home cmd-b");
        scene.shot("03-chon-va-dam");
        assert!(scene.update(|e, _, _| e.latency_ms.is_some()), "typing latency is measured");

        // Saving writes the copy; the fixture it came from is untouched.
        let before = std::fs::read(&original).expect("read");
        scene.keys("cmd-s");
        assert!(!scene.update(|e, _, _| e.core.dirty()));
        assert_ne!(std::fs::read(&copy).expect("read"), before);
        assert_eq!(std::fs::read(&original).expect("read"), before);

        agent_scene(&mut scene, &data);
        long_document(&mut scene);
    }

    /// A composition in the middle of a bold heading: the text behind it makes room, and cancelling
    /// leaves the document alone.
    fn composing_mid_line(scene: &mut Scene) {
        let line = "Độc lập - Tự do - Hạnh phúc";
        let at = "Độc lập - ".len();
        scene.update(|e, _, cx| {
            let doc = &e.core.session().doc;
            let paths = doc.para_paths(Default::default());
            let path = paths.into_iter().find(|p| doc.para(Default::default(), p).is_some_and(|x| x.text == line)).expect("heading");
            let pos = tubao_but_core::Pos { story: Default::default(), path, off: at };
            e.core.session_mut().set_selection(tubao_but_core::Selection::caret(pos));
            cx.notify();
        });
        let right_of_caret = |scene: &mut Scene| scene.update(|e, _, _| e.core.marked_caret(usize::MAX).expect("caret").x);
        let before = right_of_caret(scene);
        scene.update(|e, w, cx| e.replace_and_mark_text_in_range(None, "vững bền ", None, w, cx));
        assert!(right_of_caret(scene) != before, "the caret is behind the composition");
        assert!(!scene.update(|e, _, _| e.core.marked_rects()).is_empty(), "underlined");
        assert_eq!(scene.text(), line, "marked text stays out of the document");
        scene.shot("10-ghep-giua-dong");
        scene.update(|e, w, cx| e.replace_and_mark_text_in_range(None, "", None, w, cx));
        assert_eq!(scene.text(), line);
        assert!(!scene.update(|e, _, _| e.core.dirty()), "cancelling leaves nothing");
    }

    /// Click, double-click and drag on the last line, which is on page 2 with the view scrolled.
    fn mouse(scene: &mut Scene) {
        assert!(scene.update(|e, _, _| e.scroll_offset().y > px(0.)), "the view is scrolled");
        // The point just right of where the caret stands, after `rights` presses from the line start.
        let at = |scene: &mut Scene, rights: usize| {
            scene.keys("home");
            for _ in 0..rights {
                scene.keys("right");
            }
            let b = scene.update(|e, w, cx| e.bounds_for_range(0..0, Bounds::default(), w, cx)).expect("caret");
            point(b.origin.x + px(1.), b.origin.y + b.size.height / 2.)
        };
        let selected = |scene: &mut Scene| scene.update(|e, w, cx| e.selected_text_range(false, w, cx).expect("selection").range);
        let (start, word, end) = (at(scene, 0), at(scene, 4), at(scene, 6));
        scene.keys("end");

        scene.cx.simulate_click(scene.window, word, Modifiers::default());
        scene.frame();
        assert_eq!(selected(scene), 4..4);

        scene.cx.simulate_event(
            scene.window,
            MouseDownEvent { button: MouseButton::Left, position: word, modifiers: Modifiers::default(), click_count: 2, first_mouse: false },
        );
        scene.cx.simulate_mouse_up(scene.window, word, MouseButton::Left, Modifiers::default());
        scene.frame();
        let double = selected(scene);
        assert!(double.start == 3 && (6..=7).contains(&double.end), "double-click selects the word: {double:?}");

        scene.cx.simulate_mouse_down(scene.window, start, MouseButton::Left, Modifiers::default());
        scene.frame();
        scene.cx.simulate_mouse_move(scene.window, end, Some(MouseButton::Left), Modifiers::default());
        scene.cx.simulate_mouse_up(scene.window, end, MouseButton::Left, Modifiers::default());
        scene.frame();
        assert_eq!(selected(scene), 0..6, "drag selects");
        scene.keys("cmd-down");
    }

    /// The agent edits the open document through the real relay, then is taken back and stopped.
    fn agent_scene(scene: &mut Scene, data: &Path) {
        scene.update(|e, _, cx| e.set_agent_allowed(true, cx));
        assert!(scene.update(|e, _, _| e.agent_allowed()));
        let mut agent = Agent::start(data);
        let init = agent.request(
            scene,
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "test", "version": "1"}}),
        );
        assert_eq!(init["result"]["serverInfo"]["name"], "tubao-but", "{init}");

        scene.keys("cmd-up");
        // Let the switch finish sliding (the test clock only moves when told to).
        scene.cx.advance_clock(Duration::from_secs(1));
        let before = scene.shot("04-truoc-khi-ai-sua");
        let scroll = scene.update(|e, _, _| e.scroll_offset());
        let mine = scene.text();
        agent.tool(scene, "select_text", json!({"text": "Gõ thử"}));
        agent.tool(scene, "type_text", json!({"text": "AI vừa sửa dòng này"}));
        assert!(scene.last_line().starts_with("AI vừa sửa dòng này: tiếng Việt"), "{}", scene.last_line());
        assert_eq!(scene.text(), mine, "the person's caret stayed where it was");
        scene.frame();
        assert_eq!(scene.update(|e, _, _| e.scroll_offset()), scroll, "the agent's edit moved the view");
        scene.keys("cmd-down");
        let after = scene.shot("05-sau-khi-ai-sua");
        assert_ne!(before, after, "the picture changed");

        two_carets(scene, &mut agent);

        assert!(scene.update(|e, _, _| e.core.can_undo_agent_turn()));
        scene.update(|e, _, _| e.core.undo_agent_turn());
        assert!(scene.last_line().starts_with("Gõ thử: tiếng Việt"), "{}", scene.last_line());

        scene.update(|e, _, cx| e.set_agent_allowed(false, cx));
        assert!(scene.update(|e, _, _| e.core.agent_selection().is_none()), "the agent's caret goes with the switch");
        let refused = agent.request(scene, "tools/call", json!({"name": "get_text", "arguments": {}}));
        assert_eq!(refused["error"]["code"], -32000, "{refused}");
    }

    /// The person's caret on one line, the agent's selection and then caret on another.
    fn two_carets(scene: &mut Scene, agent: &mut Agent) {
        scene.keys("cmd-up down down down end");
        let selected = |scene: &mut Scene| scene.update(|e, w, cx| e.selected_text_range(false, w, cx).expect("selection").range);
        let (line, at) = (scene.text(), selected(scene));
        agent.tool(scene, "select_text", json!({"text": "phối hợp và giữ liên lạc"}));
        let chosen = scene.shot("08-ai-dang-chon");
        agent.tool(scene, "type_text", json!({"text": "cùng làm và báo nhau"}));
        let typed = scene.shot("09-hai-con-tro");
        assert_ne!(chosen, typed);
        assert_eq!((scene.text(), selected(scene)), (line, at), "the person's caret stayed where it was");
        assert!(scene.update(|e, _, _| e.core.agent_caret().is_some()));
    }

    /// 123 pages: only the pages in and next to the view keep an image.
    fn long_document(scene: &mut Scene) {
        scene.update(|e, _, cx| e.set_agent_allowed(true, cx));
        assert!(scene.update(|e, _, _| e.agent_allowed()));
        scene.update(|e, w, cx| e.load(&fixture("04-dai-120-trang.docx"), w, cx));
        assert_eq!(scene.update(|e, _, _| e.core.layout().pages.len()), 123);
        assert!(!scene.update(|e, _, _| e.agent_allowed()), "opening another document turns the switch off");
        scene.shot("06-dai-trang-dau");
        assert!(scene.update(|e, _, _| e.cached_pages()) <= 4);
        scene.keys("cmd-down");
        scene.update(|e, w, cx| e.replace_text_in_range(None, " Thêm ở cuối tài liệu.", w, cx));
        scene.shot("07-dai-trang-cuoi");
        assert!(scene.update(|e, _, _| e.cached_pages()) <= 4);
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    {
        mac::run();
        println!("visual: ok");
    }
    #[cfg(not(target_os = "macos"))]
    println!("visual: BỎ QUA, chỉ chạy trên macOS");
}
