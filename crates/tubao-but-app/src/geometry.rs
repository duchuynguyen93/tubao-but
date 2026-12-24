//! The arithmetic of zooming and scroll bars, free of the window so it is tested on every system.

use tubao_but_core::PX_PER_PT;

pub(crate) const ZOOM_MIN: f32 = 0.25;
pub(crate) const ZOOM_MAX: f32 = 4.;
/// Where the keys and the buttons stop.
const STEPS: [f32; 13] = [0.25, 0.5, 0.75, 0.9, 1., 1.1, 1.25, 1.5, 1.75, 2., 2.5, 3., 4.];

/// The largest page image, in device pixels. Past it the image is stretched when drawn.
const MAX_PIXELS: f32 = 20e6;

/// How much one logical pixel of a wheel turn zooms.
const WHEEL_RATE: f32 = 0.005;

/// The strip along an edge that takes clicks for a scroll bar.
pub(crate) const BAR: f32 = 14.;
const MIN_THUMB: f32 = 24.;

pub(crate) fn clamp_zoom(zoom: f32) -> f32 {
    zoom.clamp(ZOOM_MIN, ZOOM_MAX)
}

/// The next step above (`up`) or below `zoom`.
pub(crate) fn next_step(zoom: f32, up: bool) -> f32 {
    let close = 1e-3;
    if up {
        STEPS.iter().copied().find(|s| *s > zoom + close).unwrap_or(ZOOM_MAX)
    } else {
        STEPS.iter().rev().copied().find(|s| *s < zoom - close).unwrap_or(ZOOM_MIN)
    }
}

/// The zoom after the wheel turned by `dy` logical pixels, away from the person being positive.
pub(crate) fn wheel_zoom(zoom: f32, dy: f32) -> f32 {
    clamp_zoom(zoom * (dy * WHEEL_RATE).exp())
}

/// The zoom at which a page `page` points wide, with `gap` on both sides, fills `view`.
pub(crate) fn fit_zoom(view: f32, page: f32, gap: f32) -> f32 {
    clamp_zoom((view - gap * 2.) / (page * PX_PER_PT))
}

/// Device pixels per point for the image of a `w` by `h` point page.
pub(crate) fn raster_scale(w: f32, h: f32, scale_factor: f32, zoom: f32) -> f32 {
    (PX_PER_PT * scale_factor * zoom).min((MAX_PIXELS / (w * h)).sqrt())
}

/// On one axis, the scroll that keeps the page point under `pointer` still. The page goes from
/// `old` to `new`, both as (start, length) in content pixels. What lies beside the page (the gap
/// between pages, the margins) does not stretch.
pub(crate) fn anchor_scroll(pointer: f32, scroll: f32, old: (f32, f32), new: (f32, f32)) -> f32 {
    let from_start = pointer + scroll - old.0;
    let inside = from_start.clamp(0., old.1);
    new.0 + inside / old.1 * new.1 + (from_start - inside) - pointer
}

/// A scroll bar's thumb along its track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Thumb {
    pub start: f32,
    pub len: f32,
}

/// Whether there is anything to scroll: rounding errors do not count.
pub(crate) fn scrollable(view: f32, content: f32) -> bool {
    content - view > 0.5
}

pub(crate) fn thumb(track: f32, view: f32, content: f32, scroll: f32) -> Option<Thumb> {
    if !scrollable(view, content) || track <= 0. {
        return None;
    }
    let len = (track * view / content).max(MIN_THUMB).min(track);
    let start = (track - len) * (scroll / (content - view)).clamp(0., 1.);
    Some(Thumb { start, len })
}

/// The scroll that puts a thumb of length `len` at `start`.
pub(crate) fn thumb_scroll(track: f32, len: f32, view: f32, content: f32, start: f32) -> f32 {
    let travel = track - len;
    if travel <= 0. {
        return 0.;
    }
    (start / travel).clamp(0., 1.) * (content - view).max(0.)
}

/// What a wheel or trackpad event does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wheel {
    Scroll,
    Zoom,
    Nothing,
}

/// A trackpad gesture decides once, when the fingers land, whether it zooms. The momentum that
/// follows the fingers lifting never zooms, even with the key pressed by then.
#[derive(Default)]
pub(crate) struct Gesture {
    /// Whether it zooms, and whether the fingers have lifted.
    last: Option<(bool, bool)>,
}

impl Gesture {
    /// `precise` is a trackpad's pixel delta, `key` whether the zoom modifier is held.
    pub(crate) fn wheel(&mut self, precise: bool, started: bool, ended: bool, key: bool) -> Wheel {
        let now = if key { Wheel::Zoom } else { Wheel::Scroll };
        if !precise {
            self.last = None;
            return now;
        }
        if started {
            self.last = Some((key, false));
            return now;
        }
        let Some((zooms, lifted)) = self.last else { return now };
        if lifted {
            return if zooms || key { Wheel::Nothing } else { Wheel::Scroll };
        }
        if ended {
            self.last = Some((zooms, true));
        }
        if zooms { Wheel::Zoom } else { Wheel::Scroll }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_up_and_down_and_stop_at_the_ends() {
        assert_eq!(next_step(1., true), 1.1);
        assert_eq!(next_step(1., false), 0.9);
        assert_eq!(next_step(1.3, true), 1.5);
        assert_eq!(next_step(1.3, false), 1.25);
        assert_eq!(next_step(4., true), 4.);
        assert_eq!(next_step(0.25, false), 0.25);
        assert_eq!(wheel_zoom(4., 500.), 4.);
        assert_eq!(wheel_zoom(0.25, -500.), 0.25);
        assert!(wheel_zoom(1., 20.) > 1. && wheel_zoom(1., -20.) < 1.);
    }

    #[test]
    fn fit_leaves_the_gaps() {
        let zoom = fit_zoom(1100., 595., 16.);
        assert!((595. * PX_PER_PT * zoom + 32. - 1100.).abs() < 0.01);
        assert_eq!(fit_zoom(20., 595., 16.), ZOOM_MIN);
    }

    #[test]
    fn a_large_image_stops_at_the_ceiling() {
        assert_eq!(raster_scale(595., 842., 2., 1.), PX_PER_PT * 2.);
        let scale = raster_scale(595., 842., 2., 4.);
        assert!(scale < PX_PER_PT * 8.);
        assert!((595. * scale * 842. * scale - MAX_PIXELS).abs() < 100.);
    }

    #[test]
    fn the_point_under_the_pointer_stays() {
        // 100 px into a page starting at 16, at twice the size: 200 px into it.
        let scroll = anchor_scroll(50., 66., (16., 800.), (16., 1600.));
        assert_eq!(scroll, 16. + 200. - 50.);
        // In the gap above the page: the distance to it stays in pixels.
        let scroll = anchor_scroll(50., 960., (1020., 800.), (2040., 1600.));
        assert_eq!(scroll, 2040. - 10. - 50.);
    }

    #[test]
    fn a_thumb_and_its_scroll_agree() {
        assert_eq!(thumb(400., 400., 400., 0.), None);
        assert_eq!(thumb(400., 400., 400.001, 0.), None, "rounding");
        let top = thumb(400., 400., 1600., 0.).expect("thumb");
        assert_eq!(top, Thumb { start: 0., len: 100. });
        let end = thumb(400., 400., 1600., 1200.).expect("thumb");
        assert_eq!(end.start + end.len, 400.);
        let mid = thumb(400., 400., 1600., 300.).expect("thumb");
        assert_eq!(thumb_scroll(400., mid.len, 400., 1600., mid.start), 300.);
        assert_eq!(thumb_scroll(400., 100., 400., 1600., 9999.), 1200.);
        assert_eq!(thumb_scroll(400., 100., 400., 1600., -9.), 0.);
        // A very long document keeps a thumb one can grab.
        assert_eq!(thumb(400., 400., 1e6, 0.).expect("thumb").len, MIN_THUMB);
        assert_eq!(thumb_scroll(20., 20., 400., 1600., 5.), 0.);
    }

    #[test]
    fn momentum_never_zooms() {
        let mut g = Gesture::default();
        assert_eq!(g.wheel(true, true, false, false), Wheel::Scroll);
        assert_eq!(g.wheel(true, false, false, true), Wheel::Scroll, "decided when it began");
        assert_eq!(g.wheel(true, false, true, false), Wheel::Scroll);
        assert_eq!(g.wheel(true, false, false, false), Wheel::Scroll);
        assert_eq!(g.wheel(true, false, false, true), Wheel::Nothing, "key pressed during the tail");

        assert_eq!(g.wheel(true, true, false, true), Wheel::Zoom);
        assert_eq!(g.wheel(true, false, false, false), Wheel::Zoom);
        assert_eq!(g.wheel(true, false, true, true), Wheel::Zoom);
        assert_eq!(g.wheel(true, false, false, true), Wheel::Nothing);
        assert_eq!(g.wheel(true, false, false, false), Wheel::Nothing, "nor does it scroll");

        // A wheel, and a device that reports no phases.
        assert_eq!(g.wheel(false, false, false, true), Wheel::Zoom);
        assert_eq!(g.wheel(true, false, false, true), Wheel::Zoom);
        assert_eq!(g.wheel(true, false, false, false), Wheel::Scroll);
    }
}
