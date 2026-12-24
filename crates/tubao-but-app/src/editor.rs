//! The window's state: the document, the page images, the agent bridge, and the actions.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Axis, Bounds, ClipboardItem, Context, FocusHandle, InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Pixels, Point,
    PromptButton, PromptLevel, Render, RenderImage, SharedString, Styled as _, Window, div, point, px, rgb,
};
use serde_json::json;
use tubao_but_core::bridge::{AgentRequest, Bridge};
use tubao_but_core::{APP_NAME, EditorCore, PageCache, RenderedPage};

use crate::geometry::Gesture;
use crate::keys;
use crate::strings;

/// Why the save prompt is up.
#[derive(Clone, PartialEq, Eq)]
enum After {
    Close,
    Quit,
    Open,
    /// The file already picked, when the document changed while it was being picked.
    Load(PathBuf),
}

/// A document the system asked the app to open.
struct Incoming {
    path: PathBuf,
    /// Others came with it and were dropped.
    several: bool,
}

pub struct Editor {
    pub core: EditorCore,
    pub(crate) data_dir: PathBuf,
    pub(crate) focus: FocusHandle,
    pub(crate) cache: PageCache<Arc<RenderImage>>,
    pub(crate) rendering: bool,
    pub(crate) scroll: Point<Pixels>,
    pub(crate) view: Bounds<Pixels>,
    /// Bring the caret into view at the next draw. Set by the person's actions, not the agent's.
    pub(crate) follow_caret: bool,
    pub(crate) dragging: bool,
    /// 1 is 100%. Kept when another document is opened.
    pub(crate) zoom: f32,
    /// The scroll bar being dragged, and where along its thumb it was taken.
    pub(crate) bar_drag: Option<(Axis, f32)>,
    pub(crate) bar_hover: Option<Axis>,
    pub(crate) gesture: Gesture,
    bridge: Option<Bridge>,
    calls: async_channel::Sender<AgentRequest>,
    /// The last keystroke still waiting for its page image: when, and which layout.
    pub(crate) pending_edit: Option<(Instant, u64)>,
    pub latency_ms: Option<f64>,
    message: Option<SharedString>,
    prompting: bool,
    /// Open and save panels that are up. They don't block the window.
    panels: u32,
    /// Sent by the system while the save prompt was up.
    incoming: Option<Incoming>,
    closing: bool,
}

impl Editor {
    pub fn new(data_dir: PathBuf, file: Option<&Path>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let agent_dir = tubao_but_mcp::agent_dir(&data_dir);
        let (core, message) = match file.map(|f| EditorCore::open(f, &agent_dir)) {
            Some(Ok(core)) => (core, None),
            Some(Err(e)) => (EditorCore::new(&agent_dir), Some(strings::open_failed(&e).into())),
            None => (EditorCore::new(&agent_dir), None),
        };
        let (calls, requests) = async_channel::unbounded::<AgentRequest>();
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(request) = requests.recv().await {
                let alive = this.update(cx, |this, cx| {
                    let open = this.bridge.as_ref().map(Bridge::generation);
                    request.serve(&mut this.core, open);
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let entity = cx.entity();
        window.on_window_should_close(cx, move |window, cx| entity.update(cx, |this, cx| this.may_close(After::Close, window, cx)));
        Self {
            core,
            data_dir,
            focus,
            cache: PageCache::default(),
            rendering: false,
            scroll: point(px(0.), px(0.)),
            view: Bounds::default(),
            follow_caret: false,
            dragging: false,
            zoom: 1.,
            bar_drag: None,
            bar_hover: None,
            gesture: Gesture::default(),
            bridge: None,
            calls,
            pending_edit: None,
            latency_ms: None,
            message,
            prompting: false,
            panels: 0,
            incoming: None,
            closing: false,
        }
    }

    // ---- what tests look at ----

    /// How far the pages are scrolled.
    pub fn scroll_offset(&self) -> Point<Pixels> {
        self.scroll
    }

    pub fn agent_allowed(&self) -> bool {
        self.bridge.is_some()
    }

    /// Whether every page in view has the image of the current layout.
    pub fn pages_current(&mut self, scale_factor: f32) -> bool {
        let layout = self.core.layout();
        let epoch = self.core.epoch();
        let zoom = self.zoom;
        let wanted = crate::page_view::wanted_pages(&layout, self.view.size, self.scroll, zoom);
        let scale = |page| crate::page_view::page_scale(&layout, page, scale_factor, zoom);
        !self.rendering && !wanted.is_empty() && self.cache.next_stale(None, wanted, epoch, scale).is_none()
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// The page area, in window coordinates.
    pub fn view_bounds(&self) -> Bounds<Pixels> {
        self.view
    }

    pub fn cached_pages(&self) -> usize {
        self.cache.len()
    }

    /// The message in the status bar.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    // ---- editing ----

    /// Run one of the person's edits or caret moves.
    pub(crate) fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut EditorCore)) {
        let start = Instant::now();
        let before = self.core.epoch();
        f(&mut self.core);
        let after = self.core.epoch();
        if after != before {
            self.pending_edit = Some((start, after));
        }
        self.follow_caret = true;
        self.message = None;
        cx.notify();
    }

    pub(crate) fn command(&mut self, cx: &mut Context<Self>, id: &str, params: serde_json::Value) {
        self.edit(cx, |c| c.key_command(id, params));
    }

    pub(crate) fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        let mut text = None;
        self.edit(cx, |c| text = if cut { c.cut() } else { c.copy() });
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) else { return };
        self.edit(cx, |c| c.paste(&text));
    }

    // ---- files ----

    /// Save, asking where when the document has no file; `then` runs after a successful save.
    pub(crate) fn save(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.core.path().is_some() {
            match self.core.save(None) {
                Ok(()) => then(self, window, cx),
                Err(e) => self.message = Some(strings::save_failed(&e).into()),
            }
            cx.notify();
            return;
        }
        let dir = tubao_but_mcp::platform::documents_dir().unwrap_or_else(|| self.data_dir.clone());
        let chosen = cx.prompt_for_new_path(&dir, Some(strings::SUGGESTED_NAME));
        self.panels += 1;
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            this.update_in(cx, |this, window, cx| {
                this.panels -= 1;
                let Ok(Ok(Some(path))) = chosen else { return };
                match this.core.save(Some(&path)) {
                    Ok(()) => then(this, window, cx),
                    Err(e) => this.message = Some(strings::save_failed(&e).into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Whether `after` may go ahead now. With unsaved changes it asks first and, depending on the
    /// answer, does it itself.
    fn may_close(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.closing || !self.core.dirty() {
            return true;
        }
        if self.prompting {
            return false;
        }
        self.prompting = true;
        let answers = [PromptButton::ok(strings::SAVE), PromptButton::cancel(strings::CANCEL), PromptButton::new(strings::DISCARD)];
        let answer = window.prompt(PromptLevel::Warning, strings::ASK_SAVE, Some(strings::ASK_SAVE_DETAIL), &answers, cx);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.prompting = false;
                match answer {
                    Ok(0) => this.save(move |this, window, cx| this.proceed(after, window, cx), window, cx),
                    Ok(2) => this.proceed(after, window, cx),
                    _ => {}
                }
                // If the answer brought up a save panel, this refuses the file and says so.
                if let Some(incoming) = this.incoming.take()
                    && !this.closing
                {
                    this.open_incoming(incoming, window, cx);
                }
            })
            .ok();
        })
        .detach();
        false
    }

    fn proceed(&mut self, after: After, window: &mut Window, cx: &mut Context<Self>) {
        match after {
            After::Close => {
                self.closing = true;
                window.remove_window();
            }
            After::Quit => cx.quit(),
            After::Open => self.choose_file(window, cx),
            After::Load(path) => self.load(&path, window, cx),
        }
    }

    pub(crate) fn open_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(cx, EditorCore::commit_composition);
        if self.may_close(After::Open, window, cx) {
            self.choose_file(window, cx);
        }
    }

    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(After::Close, window, cx) {
            window.remove_window();
        }
    }

    pub(crate) fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(After::Quit, window, cx) {
            cx.quit();
        }
    }

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The person has agreed to leave the document as it is now; an agent may still change it.
        let rev = self.core.session().rev();
        let chosen = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        self.panels += 1;
        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            this.update_in(cx, |this, window, cx| {
                this.panels -= 1;
                let Ok(Ok(Some(paths))) = chosen else { return };
                let Some(path) = paths.into_iter().next() else { return };
                if this.core.session().rev() == rev || this.may_close(After::Load(path.clone()), window, cx) {
                    this.load(&path, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Open what the system sent (a document opened from Finder). There is one document, so only the
    /// last file is opened, after the same question about unsaved changes as the Open button.
    pub fn open_files(&mut self, mut paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = paths.pop() else { return };
        self.open_incoming(Incoming { path, several: !paths.is_empty() }, window, cx);
    }

    /// Tell the person that only one of the files sent together was opened.
    pub fn notice_one_document(&mut self, cx: &mut Context<Self>) {
        self.message = Some(strings::OPENED_LAST_ONLY.into());
        cx.notify();
    }

    fn open_incoming(&mut self, incoming: Incoming, window: &mut Window, cx: &mut Context<Self>) {
        if self.prompting {
            // One question at a time: the newest file waits for the answer.
            self.incoming = Some(incoming);
            self.message = Some(strings::OPEN_WAITS.into());
            cx.notify();
            return;
        }
        if self.panels > 0 {
            // A panel's answer acts on the document that is open now.
            self.message = Some(strings::OPEN_REFUSED.into());
            cx.notify();
            return;
        }
        let Incoming { path, several } = incoming;
        self.edit(cx, EditorCore::commit_composition);
        if self.may_close(After::Load(path.clone()), window, cx) {
            self.load(&path, window, cx);
        }
        if several && self.message.is_none() {
            self.notice_one_document(cx);
        }
    }

    /// Replace the document with the one at `path`.
    pub fn load(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match EditorCore::open(path, &tubao_but_mcp::agent_dir(&self.data_dir)) {
            Ok(core) => {
                // The agent was let into the old document, not this one.
                self.set_agent_allowed(false, cx);
                self.core = core;
                let epoch = self.core.epoch();
                for image in self.cache.clear(epoch) {
                    cx.drop_image(image, Some(window));
                }
                self.scroll = point(px(0.), px(0.));
                self.bar_drag = None;
                self.pending_edit = None;
                self.latency_ms = None;
                self.message = None;
            }
            Err(e) => self.message = Some(strings::open_failed(&e).into()),
        }
        cx.notify();
    }

    pub(crate) fn finish_render(&mut self, result: Option<RenderedPage>, window: &mut Window, cx: &mut Context<Self>) {
        self.rendering = false;
        if let Some(r) = result
            && let Some(buffer) = image::RgbaImage::from_raw(r.width, r.height, r.bgra)
        {
            let image = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(buffer)]));
            if let Some(old) = self.cache.accept(r.page, r.epoch, r.scale, image) {
                cx.drop_image(old, Some(window));
            }
            let caret_page = self.core.caret().map(|c| c.page);
            if let Some((start, epoch)) = self.pending_edit
                && r.epoch >= epoch
                && caret_page == Some(r.page)
            {
                self.latency_ms = Some(start.elapsed().as_secs_f64() * 1000.0);
                self.pending_edit = None;
            }
        }
        cx.notify();
    }

    // ---- the agent ----

    pub fn set_agent_allowed(&mut self, allowed: bool, cx: &mut Context<Self>) {
        if !allowed {
            self.bridge = None;
            self.core.clear_agent_selection();
            self.message = None;
        } else if self.bridge.is_none() {
            match Bridge::start(&self.data_dir, self.calls.clone()) {
                Ok(bridge) => {
                    self.bridge = Some(bridge);
                    self.message = Some(strings::AGENT_ON.into());
                }
                Err(e) => self.message = Some(e.into()),
            }
        }
        cx.notify();
    }

    fn stop_agent(&mut self, cx: &mut Context<Self>) {
        self.set_agent_allowed(false, cx);
        self.message = Some(strings::AGENT_STOPPED.into());
    }

    // ---- chrome ----

    fn title(&self) -> String {
        let name = self.core.path().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
        format!("{}{} - {APP_NAME}", if self.core.dirty() { "• " } else { "" }, name.unwrap_or_else(|| strings::UNTITLED.into()))
    }

    fn button(
        &self,
        id: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        on: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Button {
        Button::new(id).ghost().label(label).on_click(cx.listener(move |this, _, window, cx| {
            window.focus(&this.focus, cx);
            on(this, window, cx);
        }))
    }

    fn toolbar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let session = self.core.session();
        let (can_undo, can_redo, allowed, can_undo_agent) =
            (session.can_undo(), session.can_redo(), self.agent_allowed(), self.core.can_undo_agent_turn());
        let separator = || div().w(px(1.)).h(px(20.)).mx(px(4.)).bg(rgb(0xd0d0d5));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .px(px(8.))
            .h(px(40.))
            .border_b_1()
            .border_color(rgb(0xd0d0d5))
            .child(self.button("open", strings::OPEN, cx, Self::open_dialog))
            .child(self.button("save", strings::SAVE, cx, |this, window, cx| this.save(|_, _, _| {}, window, cx)))
            .child(separator())
            .child(self.button("undo", strings::UNDO, cx, |this, _, cx| this.command(cx, "edit.undo", json!({}))).disabled(!can_undo))
            .child(self.button("redo", strings::REDO, cx, |this, _, cx| this.command(cx, "edit.redo", json!({}))).disabled(!can_redo))
            .child(separator())
            .child(self.button("bold", strings::BOLD, cx, |this, _, cx| this.command(cx, "format.bold", json!({}))))
            .child(self.button("italic", strings::ITALIC, cx, |this, _, cx| this.command(cx, "format.italic", json!({}))))
            .child(self.button("underline", strings::UNDERLINE, cx, |this, _, cx| this.command(cx, "format.underline", json!({}))))
            .child(div().flex_1())
            .child(Switch::new("agent").label(strings::AGENT_SWITCH).checked(allowed).on_click(cx.listener(|this, on: &bool, window, cx| {
                window.focus(&this.focus, cx);
                this.set_agent_allowed(*on, cx);
            })))
            .child(self.button("stop-agent", strings::STOP_AGENT, cx, |this, _, cx| this.stop_agent(cx)).disabled(!allowed))
            .child(
                self.button("undo-agent", strings::UNDO_AGENT, cx, |this, _, cx| this.edit(cx, EditorCore::undo_agent_turn))
                    .disabled(!can_undo_agent),
            )
    }

    fn status_bar(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let pages = self.core.layout().pages.len();
        let page = self.core.caret().map_or(1, |c| c.page + 1);
        let words = self.core.word_count();
        let zoom = strings::percent(self.zoom);
        let zooms = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(2.))
            .child(self.button("zoom-out", strings::MINUS, cx, |this, _, cx| this.zoom_step(false, cx)).xsmall())
            .child(self.button("zoom-reset", "", cx, |this, _, cx| this.zoom_to(1., cx)).label(zoom).xsmall().min_w(px(46.)))
            .child(self.button("zoom-in", strings::PLUS, cx, |this, _, cx| this.zoom_step(true, cx)).xsmall())
            .child(self.button("fit-width", strings::FIT_WIDTH, cx, |this, _, cx| this.fit_width(cx)).xsmall());
        div()
            .flex()
            .flex_none()
            .gap(px(12.))
            .px(px(12.))
            .h(px(26.))
            .items_center()
            .text_size(px(12.))
            .text_color(rgb(0x55555d))
            .border_t_1()
            .border_color(rgb(0xd0d0d5))
            .child(div().flex_none().child(strings::status(page, pages, words, self.latency_ms)))
            .child(div().flex_1().min_w_0().truncate().text_right().child(self.message.clone().unwrap_or_default()))
            .child(zooms)
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.set_window_title(&self.title());
        window.set_window_edited(self.core.dirty());
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xf6f6f7))
            .text_color(rgb(0x1c1c22))
            .key_context(keys::CONTEXT)
            .track_focus(&self.focus)
            .map(|d| crate::actions::register(d, cx))
            .child(self.toolbar(cx))
            .child(self.page_area(cx))
            .child(self.status_bar(cx))
    }
}
