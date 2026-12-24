//! The real window, rendered off screen by GPUI's Metal renderer, driven like a person and like an
//! agent (through the built `tubao-but-mcp` binary). Screenshots go to `$TUBAO_BUT_SHOTS_DIR`, by default
//! `tubao-but-shots` next to the test binary.
//!
//! `harness = false`: AppKit only works on the main thread.

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdin, Command, Stdio};
    use std::rc::Rc;
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, Axis, Bounds, Context, Entity, EntityInputHandler as _, EventEmitter, FocusHandle, Focusable,
        IntoElement, Modifiers, MouseButton, MouseDownEvent, PinchEvent, Pixels, Point, PromptResponse, Render, ScrollDelta, ScrollEvent, TouchPhase,
        VisualTestAppContext, Window, div, point, px, size,
    };
    use serde_json::{Value, json};
    use tubao_but_app::{Config, Editor, strings};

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

        /// Click the button with this element id, as the pointer would.
        fn click_id(&mut self, id: &'static str) {
            self.cx.update_window(self.window, |_, window, cx| window.click(id, cx)).expect("window");
            self.frame();
        }

        fn wheel(&mut self, at: Point<Pixels>, delta: ScrollDelta, modifiers: Modifiers, touch_phase: TouchPhase) {
            self.cx.simulate_event(self.window, ScrollEvent { position: at, delta, modifiers, touch_phase, ..Default::default() });
            self.frame();
        }

        fn zoom(&mut self) -> f32 {
            self.update(|e, _, _| e.zoom())
        }

        fn scroll(&mut self) -> Point<Pixels> {
            self.update(|e, _, _| e.scroll_offset())
        }

        fn view(&mut self) -> Bounds<Pixels> {
            self.update(|e, _, _| e.view_bounds())
        }

        /// The page and point (in points) under a window position.
        fn page_point(&mut self, at: Point<Pixels>) -> (usize, f32, f32) {
            self.update(move |e, _, _| e.page_at(at)).expect("a page")
        }

        fn thumb(&mut self, axis: Axis) -> Option<Bounds<Pixels>> {
            self.update(move |e, _, _| e.thumb_bounds(axis))
        }

        fn selection(&mut self) -> String {
            self.update(|e, _, _| format!("{:?}", e.core.session().sel))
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
            // Zoomed in, a page can reach both edges: hold the status bar to the toolbar's colour too.
            assert_eq!(*image.get_pixel(image.width() / 2, status_y), bar, "the status bar was painted over");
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
        scroll_bars(&mut scene);
        zooming(&mut scene);
        opened_by_the_system(&mut scene, dir.path());
    }

    /// Stands in for the save prompt, which would otherwise be an alert nobody answers.
    struct TestPrompt {
        focus: FocusHandle,
    }

    impl Render for TestPrompt {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    impl Focusable for TestPrompt {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    impl EventEmitter<PromptResponse> for TestPrompt {}

    /// The prompts raised so far.
    type Prompts = Rc<RefCell<Vec<Entity<TestPrompt>>>>;

    /// Files the system sends to the running app: a changed document is asked about, never replaced
    /// outright, and a second file never raises a second question.
    fn opened_by_the_system(scene: &mut Scene, dir: &Path) {
        let prompts = Prompts::default();
        let raised = prompts.clone();
        scene.cx.update(|cx| {
            cx.set_prompt_builder(move |_, _, _, _, handle, window, cx| {
                let view = cx.new(|cx| TestPrompt { focus: cx.focus_handle() });
                raised.borrow_mut().push(view.clone());
                handle.with_view(view, window, cx)
            });
        });
        let answer = |scene: &mut Scene, choice: usize| {
            let prompt = prompts.borrow().last().expect("a prompt").clone();
            scene.cx.update(|cx| prompt.update(cx, |_, cx| cx.emit(PromptResponse(choice))));
            scene.frame();
        };
        let copy_as = |name: &str| {
            let path = dir.join(name);
            std::fs::copy(fixture("01-cong-van.docx"), &path).expect("copy");
            path
        };
        let (mine, second, third) = (copy_as("đang sửa.docx"), copy_as("gửi sau.docx"), copy_as("gửi sau nữa.docx"));
        let open = |scene: &mut Scene, paths: &[&PathBuf]| {
            let paths: Vec<PathBuf> = paths.iter().map(|p| (*p).clone()).collect();
            scene.update(move |e, w, cx| e.open_files(paths, w, cx));
            scene.frame();
        };
        let held = |scene: &mut Scene| scene.update(|e, _, _| (e.core.path(), e.core.dirty()));

        // An unchanged document is replaced without a question; of several files, the last one opens.
        open(scene, &[&second, &mine]);
        assert_eq!(held(scene), (Some(mine.clone()), false));
        assert_eq!(scene.update(|e, _, _| e.message().map(str::to_owned)).as_deref(), Some(strings::OPENED_LAST_ONLY));
        assert!(prompts.borrow().is_empty());

        // Half a word in the input method is a change too.
        scene.update(|e, w, cx| e.replace_and_mark_text_in_range(None, "chữ đang ghép", None, w, cx));
        open(scene, &[&second]);
        assert_eq!(prompts.borrow().len(), 1, "asked");
        assert_eq!(held(scene), (Some(mine.clone()), true), "and not replaced");
        open(scene, &[&third]);
        assert_eq!(prompts.borrow().len(), 1, "one question at a time");
        assert_eq!(held(scene), (Some(mine.clone()), true));
        // Cancel: the document stays, and the file sent meanwhile is asked about in turn.
        answer(scene, 1);
        assert_eq!(prompts.borrow().len(), 2);
        assert_eq!(held(scene), (Some(mine.clone()), true));
        answer(scene, 1);
        assert_eq!(prompts.borrow().len(), 2, "nothing left waiting");
        assert_eq!(held(scene), (Some(mine.clone()), true));

        // Don't save: the file opens.
        open(scene, &[&third]);
        answer(scene, 2);
        assert_eq!(held(scene), (Some(third), false));
        scene.cx.update(|cx| cx.reset_prompt_builder());
    }

    /// On the 123 pages: drag the thumb, click the track, and neither is an edit.
    fn scroll_bars(scene: &mut Scene) {
        scene.keys("cmd-up");
        let view = scene.view();
        assert!(scene.thumb(Axis::Horizontal).is_none(), "the page fits at 100%");
        let thumb = scene.thumb(Axis::Vertical).expect("thumb");
        let (sel, rev) = (scene.selection(), scene.update(|e, _, _| e.core.session().rev()));
        // Grabbed, not moved: the view stays.
        let top = scene.scroll().y;
        let grab = thumb.center();
        scene.cx.simulate_mouse_down(scene.window, grab, MouseButton::Left, Modifiers::default());
        scene.frame();
        assert_eq!(scene.scroll().y, top);
        // Dragged on well past the page area.
        let below = point(grab.x, view.bottom() + px(100.));
        scene.cx.simulate_mouse_move(scene.window, below, Some(MouseButton::Left), Modifiers::default());
        scene.frame();
        let end = scene.scroll().y;
        let last = scene.page_point(point(view.center().x, view.bottom() - px(40.)));
        assert_eq!(last.0, 122, "the last page is in view");
        assert_eq!(scene.selection(), sel, "the caret did not move");
        assert_eq!(scene.update(|e, _, _| e.core.session().rev()), rev);
        // Let the AI switch, turned off by opening a document, finish sliding.
        scene.cx.advance_clock(Duration::from_secs(1));
        scene.shot("13-keo-thanh-cuon");
        assert!(scene.update(|e, _, _| e.cached_pages()) <= 4);
        scene.cx.simulate_mouse_up(scene.window, below, MouseButton::Left, Modifiers::default());
        scene.cx.simulate_mouse_move(scene.window, grab, None, Modifiers::default());
        scene.frame();
        assert_eq!(scene.scroll().y, end, "let go");

        // A click on the track jumps one view.
        scene.cx.simulate_click(scene.window, point(grab.x, view.top() + px(40.)), Modifiers::default());
        scene.frame();
        assert!((scene.scroll().y - (end - view.size.height)).abs() < px(0.5));
        assert_eq!(scene.selection(), sel);

        // Half a word in the input method survives the bars and the zoom.
        scene.keys("cmd-down");
        scene.update(|e, w, cx| e.replace_and_mark_text_in_range(None, " đang ghép", None, w, cx));
        scene.frame();
        let (sel, rev) = (scene.selection(), scene.update(|e, _, _| e.core.session().rev()));
        let held = |scene: &mut Scene| {
            assert_eq!(scene.update(|e, _, _| e.core.marked_text().map(str::to_owned)).as_deref(), Some(" đang ghép"));
            assert_eq!(scene.selection(), sel);
            assert_eq!(scene.update(|e, _, _| e.core.session().rev()), rev);
        };
        let thumb = scene.thumb(Axis::Vertical).expect("thumb");
        scene.cx.simulate_mouse_down(scene.window, thumb.center(), MouseButton::Left, Modifiers::default());
        scene.cx.simulate_mouse_move(scene.window, point(thumb.center().x, view.top()), Some(MouseButton::Left), Modifiers::default());
        scene.cx.simulate_mouse_up(scene.window, point(thumb.center().x, view.top()), MouseButton::Left, Modifiers::default());
        scene.frame();
        assert_eq!(scene.scroll().y, px(0.), "dragged to the top");
        held(scene);
        scene.keys("cmd-=");
        scene.click_id("zoom-in");
        assert_eq!(scene.zoom(), 1.25);
        held(scene);
        scene.click_id("zoom-reset");
        held(scene);
        scene.update(|e, w, cx| e.replace_and_mark_text_in_range(None, "", None, w, cx));
    }

    /// Clicks must land on the same character at any zoom: note where the caret stands after a few
    /// presses of the right arrow, then click there from elsewhere.
    fn click_hits(scene: &mut Scene) {
        scene.keys("home");
        for rights in [0, 5] {
            scene.keys("home");
            for _ in 0..rights {
                scene.keys("right");
            }
            let want = scene.selection();
            let caret = scene.update(|e, w, cx| e.bounds_for_range(0..0, Bounds::default(), w, cx)).expect("caret");
            let in_content = point(caret.origin.x + px(1.), caret.origin.y + caret.size.height / 2.) + scene.scroll();
            scene.keys("end");
            assert_ne!(scene.selection(), want);
            let at = in_content - scene.scroll();
            scene.cx.simulate_click(scene.window, at, Modifiers::default());
            scene.frame();
            assert_eq!(scene.selection(), want, "{rights} characters in, zoom {}", scene.zoom());
        }
    }

    fn zooming(scene: &mut Scene) {
        // Another document keeps the zoom, and zooming is no change to it.
        scene.keys("cmd-= cmd-+ cmd-=");
        assert_eq!(scene.zoom(), 1.5);
        scene.update(|e, w, cx| e.load(&fixture("01-cong-van.docx"), w, cx));
        scene.frame();
        assert_eq!(scene.zoom(), 1.5);
        scene.update(|e, _, cx| {
            let doc = &e.core.session().doc;
            let paths = doc.para_paths(Default::default());
            let path = paths.into_iter().find(|p| doc.para(Default::default(), p).is_some_and(|x| x.text.starts_with("Độc lập"))).expect("heading");
            e.core.session_mut().set_selection(tubao_but_core::Selection::caret(tubao_but_core::Pos { story: Default::default(), path, off: 0 }));
            cx.notify();
        });
        click_hits(scene);
        scene.keys("home shift-right shift-right shift-right shift-right shift-right shift-right shift-right");
        // Let the AI switch, turned off by opening a document, finish sliding.
        scene.cx.advance_clock(Duration::from_secs(1));
        scene.shot("11-phong-150");

        scene.keys("cmd-- cmd-- cmd-- cmd-- cmd-- cmd--");
        assert_eq!(scene.zoom(), 0.5);
        click_hits(scene);
        scene.keys("home shift-right shift-right shift-right shift-right shift-right shift-right shift-right");
        scene.shot("12-thu-50");
        assert!(!scene.update(|e, _, _| e.core.dirty()));
        assert!(!scene.update(|e, _, _| e.core.session().can_undo()));

        scene.keys("cmd-0");
        assert_eq!(scene.zoom(), 1.);
        scene.click_id("zoom-out");
        assert_eq!(scene.zoom(), 0.9);
        scene.click_id("zoom-reset");
        assert_eq!(scene.zoom(), 1.);
        // The buttons hand the keyboard back to the page.
        scene.keys("cmd-=");
        assert_eq!(scene.zoom(), 1.1);

        anchors(scene);
    }

    /// What is under the pointer (or the middle of the view, for keys) stays there.
    fn anchors(scene: &mut Scene) {
        scene.update(|e, w, cx| e.load(&fixture("04-dai-120-trang.docx"), w, cx));
        scene.update(|e, _, cx| e.zoom_to(2., cx));
        scene.frame();
        let view = scene.view();
        let plain = Modifiers::default();
        let command = Modifiers { platform: true, ..Modifiers::default() };
        let pointer = view.origin + point(px(400.), px(250.));
        // Somewhere in the middle of the document, and sideways too.
        let from = scene.scroll();
        scene.wheel(pointer, ScrollDelta::Pixels(point(px(-100.), px(-30000.))), plain, TouchPhase::Moved);
        assert_eq!(scene.scroll(), from + point(px(100.), px(30000.)));

        let same = |scene: &mut Scene, at: Point<Pixels>, was: (usize, f32, f32), what: &str| {
            let now = scene.page_point(at);
            assert!(now.0 == was.0 && (now.1 - was.1).abs() < 0.5 && (now.2 - was.2).abs() < 0.5, "{what}: {was:?} became {now:?}");
        };
        let was = scene.page_point(pointer);
        scene.wheel(pointer, ScrollDelta::Lines(point(0., 2.)), command, TouchPhase::Moved);
        assert!(scene.zoom() > 2.);
        same(scene, pointer, was, "wheel");
        scene.cx.simulate_event(scene.window, PinchEvent { position: pointer, delta: -0.2, modifiers: plain, phase: TouchPhase::Moved });
        scene.frame();
        assert!(scene.zoom() < 2.);
        same(scene, pointer, was, "pinch");
        let middle = view.center();
        let was = scene.page_point(middle);
        scene.keys("cmd-=");
        same(scene, middle, was, "key");

        // Shift turns the wheel sideways.
        let before = scene.scroll();
        let shift = Modifiers { shift: true, ..Modifiers::default() };
        scene.wheel(pointer, ScrollDelta::Lines(point(0., -2.)), shift, TouchPhase::Moved);
        assert!(scene.scroll().x > before.x && scene.scroll().y == before.y);

        // The momentum after a trackpad swipe does not zoom when Cmd goes down during it.
        let zoom = scene.zoom();
        let swipe = |y: f32| ScrollDelta::Pixels(point(px(0.), px(y)));
        scene.wheel(pointer, swipe(-10.), plain, TouchPhase::Started);
        scene.wheel(pointer, swipe(0.), plain, TouchPhase::Ended);
        scene.wheel(pointer, swipe(-30.), command, TouchPhase::Moved);
        assert_eq!(scene.zoom(), zoom);

        // The ceiling on page images still ends in a picture.
        scene.update(|e, _, cx| e.zoom_to(4., cx));
        scene.settle();
        assert!(scene.thumb(Axis::Horizontal).is_some());

        scene.click_id("fit-width");
        scene.settle();
        assert!(scene.thumb(Axis::Horizontal).is_none(), "fits, so no sideways bar");
        let left = scene.page_point(point(view.left() + px(16.), view.center().y));
        assert!(left.1.abs() < 0.5, "the page starts after the gap: {left:?}");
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
