//! The pages: where they sit, what is painted over their images, the mouse, and the text input
//! handler.

use std::ops::Range;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Axis, Bounds, ContentMask, Context, Corners, CursorStyle, DispatchPhase, ElementInputHandler, Entity, EntityInputHandler,
    Font, FontFeatures, FontStyle, FontWeight, Hitbox, HitboxBehavior, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement as _, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent, Size, Styled as _, TextAlign, TextRun,
    TouchPhase, UTF16Selection, Window, canvas, div, fill, point, px, rgb, rgba, size,
};
use tubao_but_core::{Caret, DocLayout, PX_PER_PT};

use crate::editor::Editor;
use crate::geometry::{self, BAR, Thumb, Wheel};
use crate::strings;

/// Space around and between pages, logical pixels.
const GAP: f32 = 16.;

const AGENT_COLOUR: u32 = 0x8b3fd9;
const AGENT_SELECTION: u32 = 0x8b3fd938;

/// Device pixels per point for `page`'s image.
pub(crate) fn page_scale(layout: &DocLayout, page: usize, scale_factor: f32, zoom: f32) -> f32 {
    layout.pages.get(page).map_or(PX_PER_PT * scale_factor * zoom, |p| geometry::raster_scale(p.w, p.h, scale_factor, zoom))
}

fn widest(layout: &DocLayout) -> f32 {
    layout.pages.iter().map(|p| p.w).fold(0.0f32, f32::max)
}

/// Every page's rectangle in content coordinates (before scrolling), and the content's size.
fn page_rects(layout: &DocLayout, view: Size<Pixels>, zoom: f32) -> (Vec<Bounds<Pixels>>, Size<Pixels>) {
    let ppt = PX_PER_PT * zoom;
    let width = f32::from(view.width).max(widest(layout) * ppt + GAP * 2.);
    let mut y = GAP;
    let rects = layout
        .pages
        .iter()
        .map(|p| {
            let (w, h) = (p.w * ppt, p.h * ppt);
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
pub(crate) fn wanted_pages(layout: &DocLayout, view: Size<Pixels>, scroll: Point<Pixels>, zoom: f32) -> Range<usize> {
    let (rects, _) = page_rects(layout, view, zoom);
    let v = visible(&rects, view, scroll);
    v.start.saturating_sub(1)..(v.end + 1).min(rects.len())
}

/// The page at height `y` of the content: the gap between two pages is split between them.
fn page_under(rects: &[Bounds<Pixels>], y: Pixels) -> Option<usize> {
    Some(rects.partition_point(|r| r.bottom() + px(GAP / 2.) < y).min(rects.len().checked_sub(1)?))
}

/// A rectangle given in points on `page`, as content coordinates. `ppt` is logical pixels per point.
fn on_page(page: Bounds<Pixels>, ppt: f32, x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(page.origin + point(px(x * ppt), px(y * ppt)), size(px(w * ppt), px(h * ppt)))
}

/// One scroll bar: its thumb on a track that starts at the view's top or left edge.
struct Bar {
    thumb: Thumb,
    track: f32,
    view: f32,
    content: f32,
}

fn bar(view: Size<Pixels>, content: Size<Pixels>, scroll: Point<Pixels>, axis: Axis) -> Option<Bar> {
    let (w, h) = (f32::from(view.width), f32::from(view.height));
    let (cw, ch) = (f32::from(content.width), f32::from(content.height));
    // With both bars up, each track stops short of the corner.
    let (view, content, scroll, other) = match axis {
        Axis::Vertical => (h, ch, f32::from(scroll.y), geometry::scrollable(w, cw)),
        Axis::Horizontal => (w, cw, f32::from(scroll.x), geometry::scrollable(h, ch)),
    };
    let track = view - if other { BAR } else { 0. };
    Some(Bar { thumb: geometry::thumb(track, view, content, scroll)?, track, view, content })
}

/// The strip of `view` that belongs to a bar, corner included.
fn strip(view: Bounds<Pixels>, axis: Axis) -> Bounds<Pixels> {
    match axis {
        Axis::Vertical => Bounds::new(point(view.right() - px(BAR), view.top()), size(px(BAR), view.size.height)),
        Axis::Horizontal => Bounds::new(point(view.left(), view.bottom() - px(BAR)), size(view.size.width, px(BAR))),
    }
}

fn thumb_rect(view: Bounds<Pixels>, axis: Axis, thumb: Thumb, thick: f32) -> Bounds<Pixels> {
    let inset = px(thick + 2.);
    match axis {
        Axis::Vertical => Bounds::new(point(view.right() - inset, view.top() + px(thumb.start)), size(px(thick), px(thumb.len))),
        Axis::Horizontal => Bounds::new(point(view.left() + px(thumb.start), view.bottom() - inset), size(px(thumb.len), px(thick))),
    }
}

fn along(view: Bounds<Pixels>, axis: Axis, p: Point<Pixels>) -> f32 {
    f32::from(match axis {
        Axis::Vertical => p.y - view.top(),
        Axis::Horizontal => p.x - view.left(),
    })
}

impl Editor {
    /// The caret in content coordinates.
    fn caret_bounds(&mut self) -> Option<Bounds<Pixels>> {
        let caret = self.core.caret()?;
        self.bounds_of(&caret)
    }

    fn bounds_of(&mut self, caret: &Caret) -> Option<Bounds<Pixels>> {
        let layout = self.core.layout();
        let (rects, _) = page_rects(&layout, self.view.size, self.zoom);
        let mut r = on_page(*rects.get(caret.page)?, PX_PER_PT * self.zoom, caret.x, caret.top, caret.width, caret.height);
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

    fn content_size(&mut self) -> Size<Pixels> {
        let layout = self.core.layout();
        page_rects(&layout, self.view.size, self.zoom).1
    }

    fn bar(&mut self, axis: Axis) -> Option<Bar> {
        let content = self.content_size();
        bar(self.view.size, content, self.scroll, axis)
    }

    /// Where the thumb of a scroll bar is, in window coordinates.
    pub fn thumb_bounds(&mut self, axis: Axis) -> Option<Bounds<Pixels>> {
        let thumb = self.bar(axis)?.thumb;
        Some(thumb_rect(self.view, axis, thumb, 6.))
    }

    /// The scroll bar whose strip holds window position `p`.
    fn bar_at(&mut self, p: Point<Pixels>) -> Option<Axis> {
        [Axis::Vertical, Axis::Horizontal].into_iter().find(|&axis| strip(self.view, axis).contains(&p) && self.bar(axis).is_some())
    }

    fn set_scroll_along(&mut self, axis: Axis, to: f32) {
        match axis {
            Axis::Vertical => self.scroll.y = px(to),
            Axis::Horizontal => self.scroll.x = px(to),
        }
        let content = self.content_size();
        self.clamp_scroll(content);
    }

    /// A press on a scroll bar: take the thumb, or jump one view towards the pointer. None of it
    /// is an edit, so a composition stays and the view does not go back to the caret.
    fn press_bar(&mut self, axis: Axis, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(Bar { thumb, track, view, .. }) = self.bar(axis) else { return };
        let at = along(self.view, axis, p);
        // Past the track is the corner between the two bars.
        if at >= track {
            return;
        }
        if at >= thumb.start && at < thumb.start + thumb.len {
            self.bar_drag = Some((axis, at - thumb.start));
        } else {
            let now = f32::from(match axis {
                Axis::Vertical => self.scroll.y,
                Axis::Horizontal => self.scroll.x,
            });
            self.set_scroll_along(axis, if at < thumb.start { now - view } else { now + view });
        }
        cx.notify();
    }

    fn drag_bar(&mut self, axis: Axis, grab: f32, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(Bar { thumb, track, view, content }) = self.bar(axis) else { return };
        let start = along(self.view, axis, p) - grab;
        self.set_scroll_along(axis, geometry::thumb_scroll(track, thumb.len, view, content, start));
        cx.notify();
    }

    /// Change the zoom, keeping what is under `anchor` (relative to the page area) where it is.
    fn zoom_at(&mut self, zoom: f32, anchor: Point<Pixels>, cx: &mut Context<Self>) {
        let zoom = geometry::clamp_zoom(zoom);
        if zoom == self.zoom {
            return;
        }
        let layout = self.core.layout();
        let (old, _) = page_rects(&layout, self.view.size, self.zoom);
        let (new, content) = page_rects(&layout, self.view.size, zoom);
        if let Some(page) = page_under(&old, anchor.y + self.scroll.y) {
            let axis = |pointer: Pixels, scroll: Pixels, old: (Pixels, Pixels), new: (Pixels, Pixels)| {
                let span = |(start, len): (Pixels, Pixels)| (f32::from(start), f32::from(len));
                px(geometry::anchor_scroll(f32::from(pointer), f32::from(scroll), span(old), span(new)))
            };
            let (a, b) = (old[page], new[page]);
            self.scroll = point(
                axis(anchor.x, self.scroll.x, (a.origin.x, a.size.width), (b.origin.x, b.size.width)),
                axis(anchor.y, self.scroll.y, (a.origin.y, a.size.height), (b.origin.y, b.size.height)),
            );
        }
        self.zoom = zoom;
        self.clamp_scroll(content);
        cx.notify();
    }

    /// Zoom around the middle of the view.
    pub fn zoom_to(&mut self, zoom: f32, cx: &mut Context<Self>) {
        let middle = point(self.view.size.width / 2., self.view.size.height / 2.);
        self.zoom_at(zoom, middle, cx);
    }

    pub(crate) fn zoom_step(&mut self, up: bool, cx: &mut Context<Self>) {
        self.zoom_to(geometry::next_step(self.zoom, up), cx);
    }

    /// Once: the widest page fills the view.
    pub(crate) fn fit_width(&mut self, cx: &mut Context<Self>) {
        let layout = self.core.layout();
        let page = widest(&layout);
        if page > 0. && self.view.size.width > px(0.) {
            self.zoom_to(geometry::fit_zoom(f32::from(self.view.size.width), page, GAP), cx);
        }
    }

    /// Before painting: place the view, free images that scrolled away, and start the next raster.
    fn prepare(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.view = bounds;
        let layout = self.core.layout();
        let zoom = self.zoom;
        let (rects, content) = page_rects(&layout, bounds.size, zoom);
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
        let scale_factor = window.scale_factor();
        let scale = |page| page_scale(&layout, page, scale_factor, zoom);
        let epoch = self.core.epoch();
        // The caret's page first, then what is in view, then the neighbours.
        let caret = self.core.caret().map(|c| c.page);
        let next = self.cache.next_stale(caret, seen, epoch, scale).or_else(|| self.cache.next_stale(None, wanted, epoch, scale));
        let Some(page) = next else { return };
        self.rendering = true;
        let job = self.core.render_job(page, scale(page));
        let raster = cx.background_spawn(async move { job.run() });
        cx.spawn_in(window, async move |this, cx| {
            let result = raster.await;
            this.update_in(cx, |this, window, cx| this.finish_render(result, window, cx)).ok();
        })
        .detach();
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
        let (rects, content) = page_rects(&layout, bounds.size, self.zoom);
        let ppt = PX_PER_PT * self.zoom;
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
                    let r = on_page(rects[page], ppt, rect.x, rect.y, rect.w, rect.h);
                    window.paint_quad(fill(at(r), rgba(AGENT_SELECTION)));
                }
            }
        }
        for (page, rect) in self.core.selection_rects() {
            if seen.contains(&page) {
                let r = on_page(rects[page], ppt, rect.x, rect.y, rect.w, rect.h);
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
        for (page, rect) in self.core.marked_rects() {
            if seen.contains(&page) {
                let r = at(on_page(rects[page], ppt, rect.x, rect.y, rect.w, rect.h));
                window.paint_quad(fill(Bounds::new(point(r.left(), r.bottom()), size(r.size.width, px(1.))), rgb(0x111111)));
            }
        }
        if focused
            && (self.core.session().sel.is_collapsed() || self.core.marked_text().is_some())
            && let Some(caret) = self.caret_bounds()
        {
            window.paint_quad(fill(at(caret), rgb(0x111111)));
        }
        for axis in [Axis::Vertical, Axis::Horizontal] {
            let Some(Bar { thumb, .. }) = bar(bounds.size, content, self.scroll, axis) else { continue };
            let held = self.bar_drag.map_or(self.bar_hover, |(dragged, _)| Some(dragged)) == Some(axis);
            let (thick, colour) = if held { (9., 0x00000088) } else { (6., 0x00000055) };
            window.paint_quad(fill(thumb_rect(bounds, axis, thumb, thick), rgba(colour)).corner_radii(px(thick / 2.)));
        }
    }

    /// The page and point (in points) under window position `p`.
    pub fn page_at(&mut self, p: Point<Pixels>) -> Option<(usize, f32, f32)> {
        let layout = self.core.layout();
        let (rects, _) = page_rects(&layout, self.view.size, self.zoom);
        let at = p - self.view.origin + self.scroll;
        let page = page_under(&rects, at.y)?;
        let r = rects[page];
        let ppt = PX_PER_PT * self.zoom;
        Some((page, f32::from(at.x - r.origin.x) / ppt, f32::from(at.y - r.origin.y) / ppt))
    }

    pub(crate) fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some(axis) = self.bar_at(event.position) {
            self.press_bar(axis, event.position, cx);
            return;
        }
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
        if let Some((axis, grab)) = self.bar_drag {
            if event.pressed_button == Some(MouseButton::Left) {
                self.drag_bar(axis, grab, event.position, cx);
            } else {
                self.release(cx);
            }
            return;
        }
        let hover = if event.pressed_button.is_none() { self.bar_at(event.position) } else { None };
        if hover != self.bar_hover {
            self.bar_hover = hover;
            cx.notify();
        }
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

    fn release(&mut self, cx: &mut Context<Self>) {
        self.dragging = false;
        if self.bar_drag.take().is_some() {
            cx.notify();
        }
    }

    fn scroll_by(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let mut delta = event.delta.pixel_delta(px(20.));
        let precise = matches!(event.delta, ScrollDelta::Pixels(_));
        let started = matches!(event.touch_phase, TouchPhase::Started);
        let ended = matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled);
        match self.gesture.wheel(precise, started, ended, event.modifiers.secondary(cx)) {
            Wheel::Nothing => {}
            Wheel::Zoom => {
                let zoom = geometry::wheel_zoom(self.zoom, f32::from(delta.y));
                self.zoom_at(zoom, event.position - self.view.origin, cx);
            }
            Wheel::Scroll => {
                // macOS turns a shifted wheel sideways itself; the others may not.
                if event.modifiers.shift && delta.x == px(0.) {
                    delta = point(delta.y, px(0.));
                }
                self.scroll -= delta;
                let content = self.content_size();
                self.clamp_scroll(content);
                cx.notify();
            }
        }
    }

    fn pinch(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        self.zoom_at(self.zoom * (1. + event.delta), event.position - self.view.origin, cx);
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
                    move |bounds, window, cx| {
                        prepare.update(cx, |this, cx| {
                            this.prepare(bounds, window, cx);
                            // For the arrow cursor over the bars.
                            let bars = [Axis::Vertical, Axis::Horizontal]
                                .map(|axis| this.bar(axis).map(|_| window.insert_hitbox(strip(bounds, axis), HitboxBehavior::Normal)));
                            (window.insert_hitbox(bounds, HitboxBehavior::Normal), bars)
                        })
                    },
                    move |bounds, (area, bars): (Hitbox, [Option<Hitbox>; 2]), window, cx| {
                        // Not `on_pinch`: that one is deaf from a keystroke until the mouse moves, and a
                        // pinch does not move it.
                        let pinch = paint.clone();
                        window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble && area.should_handle_scroll(window) {
                                pinch.update(cx, |this, cx| this.pinch(event, cx));
                            }
                        });
                        for hitbox in bars.iter().flatten() {
                            window.set_cursor_style(CursorStyle::Arrow, hitbox);
                        }
                        if paint.read(cx).bar_drag.is_some() {
                            window.set_window_cursor_style(CursorStyle::Arrow);
                        }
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
                                release.update(cx, |this, cx| this.release(cx));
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
    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let into = self.core.ime_marked_range().map_or(0, |marked| range.start.saturating_sub(marked.start));
        let caret = self.core.marked_caret(into)?;
        let caret = self.bounds_of(&caret)?;
        Some(Bounds::new(caret.origin + self.view.origin - self.scroll, caret.size))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
