//! The pages: where they sit, what is painted over their images, the mouse, and the text input
//! handler.

use std::ops::Range;
use std::sync::{Arc, OnceLock};

use gpui_kit::{
    App, AppContext as _, Bounds, ContentMask, Context, Corners, DispatchPhase, ElementInputHandler, Entity, EntityInputHandler, Font, FontFallbacks,
    FontFeatures, FontStyle, FontWeight, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement as _, Pixels, Point, ScrollEvent, ShapedLine, SharedString, Size, Styled as _, TextAlign, TextRun, UTF16Selection, UnderlineStyle,
    Window, canvas, div, fill, point, px, rgb, rgba, size,
};
use tubao_but_core::{Caret, DocLayout, PX_PER_PT};

use crate::editor::Editor;
use crate::strings;

/// Space around and between pages, logical pixels.
const GAP: f32 = 16.;

const AGENT_COLOUR: u32 = 0x8b3fd9;
const AGENT_SELECTION: u32 = 0x8b3fd938;

/// Times New Roman, then fonts to stand in for it (the first two have the same widths).
const SERIFS: [&str; 5] = ["Times New Roman", "Liberation Serif", "Tinos", "Noto Serif", "DejaVu Serif"];

/// The first of [`SERIFS`] that is installed. Asked for a family that isn't, gpui draws in its
/// interface font and never tries the font's `fallbacks`, so the choice is made here.
fn serif_family(window: &Window) -> &'static str {
    static FAMILY: OnceLock<&str> = OnceLock::new();
    FAMILY.get_or_init(|| {
        let installed = window.text_system().all_font_names();
        SERIFS.into_iter().find(|f| installed.iter().any(|name| name == f)).unwrap_or(SERIFS[0])
    })
}

/// Device pixels per point for page images.
pub fn device_scale(scale_factor: f32) -> f32 {
    PX_PER_PT * scale_factor
}

/// Every page's rectangle in content coordinates (before scrolling), and the content's size.
fn page_rects(layout: &DocLayout, view: Size<Pixels>) -> (Vec<Bounds<Pixels>>, Size<Pixels>) {
    let widest = layout.pages.iter().map(|p| p.w * PX_PER_PT).fold(0.0f32, f32::max);
    let width = f32::from(view.width).max(widest + GAP * 2.);
    let mut y = GAP;
    let rects = layout
        .pages
        .iter()
        .map(|p| {
            let (w, h) = (p.w * PX_PER_PT, p.h * PX_PER_PT);
            let r = Bounds::new(point(px((width - w) / 2.), px(y)), size(px(w), px(h)));
            y += h + GAP;
            r
        })
        .collect();
    (rects, size(px(width), px(y)))
}

fn visible(rects: &[Bounds<Pixels>], view: Size<Pixels>, scroll: Point<Pixels>) -> Range<usize> {
    let first = rects.partition_point(|r| r.bottom() < scroll.y);
    let last = rects.partition_point(|r| r.top() <= scroll.y + view.height);
    first..last.max(first)
}

/// The pages that should have images: those in view and one on each side.
pub(crate) fn wanted_pages(layout: &DocLayout, view: Size<Pixels>, scroll: Point<Pixels>) -> Range<usize> {
    let (rects, _) = page_rects(layout, view);
    let v = visible(&rects, view, scroll);
    v.start.saturating_sub(1)..(v.end + 1).min(rects.len())
}

/// A rectangle given in points on `page`, as content coordinates.
fn on_page(page: Bounds<Pixels>, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(page.origin + point(px(x * PX_PER_PT), px(y * PX_PER_PT)), size(px(w * PX_PER_PT), px(h * PX_PER_PT)))
}

impl Editor {
    /// The caret in content coordinates.
    fn caret_bounds(&mut self) -> Option<Bounds<Pixels>> {
        let caret = self.core.caret()?;
        self.bounds_of(&caret)
    }

    fn bounds_of(&mut self, caret: &Caret) -> Option<Bounds<Pixels>> {
        let layout = self.core.layout();
        let (rects, _) = page_rects(&layout, self.view.size);
        let mut r = on_page(*rects.get(caret.page)?, caret.x, caret.top, caret.width, caret.height);
        if caret.width == 0. {
            r.size.width = px(1.5);
        }
        if caret.height == 0. {
            r.size.height = px(1.5);
        }
        Some(r)
    }

    fn clamp_scroll(&mut self, content: Size<Pixels>) {
        let max = point((content.width - self.view.size.width).max(px(0.)), (content.height - self.view.size.height).max(px(0.)));
        self.scroll = point(self.scroll.x.clamp(px(0.), max.x), self.scroll.y.clamp(px(0.), max.y));
    }

    /// Before painting: place the view, free images that scrolled away, and start the next raster.
    fn prepare(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.view = bounds;
        let layout = self.core.layout();
        let (rects, content) = page_rects(&layout, bounds.size);
        if std::mem::take(&mut self.follow_caret)
            && let Some(c) = self.caret_bounds()
        {
            let margin = px(24.);
            if c.top() - margin < self.scroll.y {
                self.scroll.y = c.top() - margin;
            } else if c.bottom() + margin > self.scroll.y + bounds.size.height {
                self.scroll.y = c.bottom() + margin - bounds.size.height;
            }
            if c.left() - margin < self.scroll.x {
                self.scroll.x = c.left() - margin;
            } else if c.right() + margin > self.scroll.x + bounds.size.width {
                self.scroll.x = c.right() + margin - bounds.size.width;
            }
        }
        self.clamp_scroll(content);

        let seen = visible(&rects, bounds.size, self.scroll);
        let wanted = seen.start.saturating_sub(1)..(seen.end + 1).min(rects.len());
        for image in self.cache.retain(wanted.clone()) {
            cx.drop_image(image, Some(window));
        }
        if self.rendering {
            return;
        }
        let scale = device_scale(window.scale_factor());
        let epoch = self.core.epoch();
        // The caret's page first, then what is in view, then the neighbours.
        let caret = self.core.caret().map(|c| c.page);
        let next = self.cache.next_stale(caret, seen, epoch, scale).or_else(|| self.cache.next_stale(None, wanted, epoch, scale));
        let Some(page) = next else { return };
        self.rendering = true;
        let job = self.core.render_job(page, scale);
        let raster = cx.background_spawn(async move { job.run() });
        cx.spawn_in(window, async move |this, cx| {
            let result = raster.await;
            this.update_in(cx, |this, window, cx| this.finish_render(result, window, cx)).ok();
        })
        .detach();
    }

    /// The composition, shaped in a font close to the text around it.
    fn marked_line(&self, text: &str, height: Pixels, window: &Window) -> ShapedLine {
        let font = Font {
            family: serif_family(window).into(),
            features: FontFeatures::default(),
            fallbacks: Some(FontFallbacks::from_fonts(SERIFS[1..].iter().map(ToString::to_string).collect())),
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        };
        let run = TextRun {
            len: text.len(),
            font,
            color: rgb(0x111111).into(),
            background_color: None,
            underline: Some(UnderlineStyle { thickness: px(1.), color: None, wavy: false }),
            strikethrough: None,
        };
        window.text_system().shape_line(SharedString::from(text.to_string()), height * 0.87, &[run], None)
    }

    /// The agent's caret: a purple bar with its name over it.
    fn paint_agent_caret(&self, mut caret: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        caret.size.width = caret.size.width.max(px(2.));
        window.paint_quad(fill(caret, rgb(AGENT_COLOUR)));
        let font = Font {
            family: "Helvetica".into(),
            features: FontFeatures::default(),
            fallbacks: None,
            weight: FontWeight::BOLD,
            style: FontStyle::Normal,
        };
        let run = TextRun {
            len: strings::AGENT_CARET.len(),
            font,
            color: rgb(0xffffff).into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let label = window.text_system().shape_line(strings::AGENT_CARET.into(), px(9.), &[run], None);
        let height = px(12.);
        let tag = Bounds::new(point(caret.left(), caret.top() - height), size(label.width + px(6.), height));
        window.paint_quad(fill(tag, rgb(AGENT_COLOUR)));
        label.paint(tag.origin + point(px(3.), px(0.)), height, TextAlign::Left, None, window, cx).ok();
    }

    fn paint_pages(&mut self, bounds: Bounds<Pixels>, focused: bool, window: &mut Window, cx: &mut App) {
        let layout = self.core.layout();
        let (rects, content) = page_rects(&layout, bounds.size);
        let shift = bounds.origin - self.scroll;
        let at = |r: Bounds<Pixels>| Bounds::new(r.origin + shift, r.size);
        let seen = visible(&rects, bounds.size, self.scroll);

        window.paint_quad(fill(bounds, rgb(0xd9d9de)));
        for page in seen.clone() {
            let r = at(rects[page]);
            window.paint_quad(fill(r, rgb(0xffffff)));
            // Until the new image is ready the old one stays: no flash.
            if let Some(image) = self.cache.get(page) {
                window.paint_image(r, r, Corners::default(), Arc::clone(image), 0, false).ok();
            }
        }
        // The agent's caret and selection, while it is let in. The view never follows them.
        let agent = self.agent_allowed();
        if agent {
            for (page, rect) in self.core.agent_selection_rects() {
                if seen.contains(&page) {
                    let r = on_page(rects[page], rect.x, rect.y, rect.w, rect.h);
                    window.paint_quad(fill(at(r), rgba(AGENT_SELECTION)));
                }
            }
        }
        for (page, rect) in self.core.selection_rects() {
            if seen.contains(&page) {
                let r = on_page(rects[page], rect.x, rect.y, rect.w, rect.h);
                window.paint_quad(fill(at(r), rgba(0x2f6fde4d)));
            }
        }
        if agent
            && let Some(caret) = self.core.agent_caret()
            && seen.contains(&caret.page)
            && let Some(bounds) = self.bounds_of(&caret)
        {
            self.paint_agent_caret(at(bounds), window, cx);
        }
        if let Some(caret) = self.caret_bounds() {
            let mut caret = at(caret);
            if let Some(text) = self.core.marked_text().map(str::to_string) {
                let line = self.marked_line(&text, caret.size.height, window);
                let under = Bounds::new(caret.origin, size(line.width, caret.size.height));
                window.paint_quad(fill(under, rgb(0xffffff)));
                line.paint(caret.origin, caret.size.height, TextAlign::Left, None, window, cx).ok();
                let end = self.core.ime_selected_range().zip(self.core.ime_marked_range()).map_or(0, |(s, m)| s.end.saturating_sub(m.start));
                caret.origin.x += line.x_for_index(tubao_but_core::offsets::utf16_to_byte(&text, end));
            }
            if focused && (self.core.session().sel.is_collapsed() || self.core.marked_text().is_some()) {
                window.paint_quad(fill(caret, rgb(0x111111)));
            }
        }
        // Where the view is in the document.
        if content.height > bounds.size.height {
            let ratio = f32::from(bounds.size.height) / f32::from(content.height);
            let thumb = (bounds.size.height * ratio).max(px(24.));
            let travel = bounds.size.height - thumb;
            let y = travel * (f32::from(self.scroll.y) / f32::from(content.height - bounds.size.height));
            let r = Bounds::new(point(bounds.right() - px(8.), bounds.top() + y), size(px(5.), thumb));
            window.paint_quad(fill(r, rgba(0x00000055)).corner_radii(px(2.5)));
        }
    }

    /// The page and point (in points) under window position `p`.
    fn page_at(&mut self, p: Point<Pixels>) -> Option<(usize, f32, f32)> {
        let layout = self.core.layout();
        let (rects, _) = page_rects(&layout, self.view.size);
        let at = p - self.view.origin + self.scroll;
        let page = rects.partition_point(|r| r.bottom() + px(GAP / 2.) < at.y).min(rects.len().checked_sub(1)?);
        let r = rects[page];
        Some((page, f32::from(at.x - r.origin.x) / PX_PER_PT, f32::from(at.y - r.origin.y) / PX_PER_PT))
    }

    pub(crate) fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some((page, x, y)) = self.page_at(event.position) else { return };
        let extend = event.modifiers.shift;
        let clicks = event.click_count;
        self.dragging = clicks == 1;
        self.edit(cx, |core| {
            core.click(page, x, y, extend);
            match clicks {
                2 => core.key_command("select.word", serde_json::json!({})),
                3.. => core.key_command("select.paragraph", serde_json::json!({})),
                _ => {}
            }
        });
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.dragging {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.dragging = false;
            return;
        }
        if let Some((page, x, y)) = self.page_at(event.position) {
            self.edit(cx, |core| core.click(page, x, y, true));
        }
    }

    fn scroll_by(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(px(20.));
        self.scroll -= delta;
        let layout = self.core.layout();
        let (_, content) = page_rects(&layout, self.view.size);
        self.clamp_scroll(content);
        cx.notify();
    }

    pub(crate) fn page_area(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let entity: Entity<Self> = cx.entity();
        let (prepare, paint) = (entity.clone(), entity);
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .cursor_text()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(|this, event, _, cx| this.scroll_by(event, cx)))
            .child(
                canvas(
                    move |bounds, window, cx| prepare.update(cx, |this, cx| this.prepare(bounds, window, cx)),
                    move |bounds, (), window, cx| {
                        let focus = paint.read(cx).focus.clone();
                        window.handle_input(&focus, ElementInputHandler::new(bounds, paint.clone()), cx);
                        let focused = focus.is_focused(window);
                        // Pages scrolled half out of view must not cover the bars around them.
                        window.with_content_mask(Some(ContentMask { bounds }), |window| {
                            paint.update(cx, |this, cx| this.paint_pages(bounds, focused, window, cx));
                        });
                        // Drags go on outside the page area.
                        let drag = paint.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                drag.update(cx, |this, cx| this.mouse_move(event, cx));
                            }
                        });
                        let release = paint.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                release.update(cx, |this, _| this.dragging = false);
                            }
                        });
                    },
                )
                .size_full(),
            )
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let (text, actual) = self.core.ime_text_for_range(range)?;
        *adjusted = Some(actual);
        Some(text)
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.core.ime_selected_range()?, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.core.ime_marked_range()
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.core.marked_text().is_some() {
            self.edit(cx, tubao_but_core::EditorCore::commit_composition);
        }
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        // Keys such as Escape arrive as control characters. One of those alone is not "insert
        // nothing", which would delete the selection.
        let kept: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
        if kept.is_empty() && !text.is_empty() {
            return;
        }
        self.edit(cx, |core| core.ime_replace_text(range, &kept));
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit(cx, |core| core.ime_set_marked(range, new_text, selected));
    }

    /// Where the input method puts its candidate window.
    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, window: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let caret = self.caret_bounds()?;
        let mut origin = caret.origin + self.view.origin - self.scroll;
        if let (Some(text), Some(marked)) = (self.core.marked_text().map(str::to_string), self.core.ime_marked_range()) {
            let line = self.marked_line(&text, caret.size.height, window);
            let into = range.start.saturating_sub(marked.start);
            origin.x += line.x_for_index(tubao_but_core::offsets::utf16_to_byte(&text, into));
        }
        Some(Bounds::new(origin, caret.size))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
