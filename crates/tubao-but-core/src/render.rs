//! Page images: what to raster, off the UI thread, and which results are still wanted.

use std::collections::HashMap;
use std::sync::Arc;

use wordcraft_doc::Document;
use wordcraft_layout::DocLayout;
use wordcraft_render::{RenderOptions, render_page};

use crate::EditorCore;

/// Logical pixels per point at 100% zoom.
pub const PX_PER_PT: f32 = 96.0 / 72.0;

/// A snapshot that can be rastered on any thread.
pub struct RenderJob {
    pub page: usize,
    pub epoch: u64,
    /// Device pixels per point.
    pub scale: f32,
    doc: Document,
    layout: Arc<DocLayout>,
}

pub struct RenderedPage {
    pub page: usize,
    pub epoch: u64,
    pub scale: f32,
    pub width: u32,
    pub height: u32,
    /// Straight-alpha BGRA, what GPUI uploads.
    pub bgra: Vec<u8>,
}

/// The engine's premultiplied RGBA to straight BGRA, in place.
pub fn to_bgra(pixels: &mut [u8]) {
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in px.iter_mut().take(3) {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

impl RenderJob {
    pub fn run(self) -> Option<RenderedPage> {
        let page = self.layout.pages.get(self.page)?;
        let mut image = render_page(&self.doc, page, self.scale, &RenderOptions::default());
        to_bgra(&mut image.pixels);
        Some(RenderedPage { page: self.page, epoch: self.epoch, scale: self.scale, width: image.width, height: image.height, bgra: image.pixels })
    }
}

impl EditorCore {
    /// A snapshot of `page`. Cheap: the document's blocks and the layout are shared.
    pub fn render_job(&mut self, page: usize, scale: f32) -> RenderJob {
        let layout = self.layout();
        let (doc, epoch) = (self.showing().0.clone(), self.epoch());
        RenderJob { page, epoch, scale, doc, layout }
    }
}

struct Cached<T> {
    epoch: u64,
    scale: f32,
    image: T,
}

/// The images of the pages in and next to the view. `T` is whatever the window draws; what falls
/// out is handed back so it can be freed.
pub struct PageCache<T> {
    pages: HashMap<usize, Cached<T>>,
    /// Results older than this belong to a document that is gone.
    min_epoch: u64,
}

impl<T> Default for PageCache<T> {
    fn default() -> Self {
        Self { pages: HashMap::new(), min_epoch: 0 }
    }
}

impl<T: Clone> PageCache<T> {
    pub fn get(&self, page: usize) -> Option<&T> {
        self.pages.get(&page).map(|c| &c.image)
    }

    /// The layout generation of `page`'s image.
    pub fn epoch_of(&self, page: usize) -> Option<u64> {
        self.pages.get(&page).map(|c| c.epoch)
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    /// Forget every page, returning the images.
    pub fn clear(&mut self, min_epoch: u64) -> Vec<T> {
        self.min_epoch = min_epoch;
        self.pages.drain().map(|(_, c)| c.image).collect()
    }

    /// Keep only the pages in `wanted`, returning the images dropped.
    pub fn retain(&mut self, wanted: std::ops::Range<usize>) -> Vec<T> {
        let gone: Vec<usize> = self.pages.keys().copied().filter(|p| !wanted.contains(p)).collect();
        gone.iter().filter_map(|p| self.pages.remove(p)).map(|c| c.image).collect()
    }

    /// Store a finished raster. Returns the image to free: the one replaced, or `image` itself
    /// when something newer is already shown. A result that is behind the current layout but
    /// ahead of what is shown is kept, so the page keeps moving while typing outruns the raster.
    pub fn accept(&mut self, page: usize, epoch: u64, scale: f32, image: T) -> Option<T> {
        if epoch < self.min_epoch || self.pages.get(&page).is_some_and(|c| c.epoch > epoch) {
            return Some(image);
        }
        self.pages.insert(page, Cached { epoch, scale, image }).map(|c| c.image)
    }

    /// The next page to raster: `first` (the caret's) before the rest of `wanted`, in order.
    /// `scale` is the raster scale each page wants now.
    pub fn next_stale(&self, first: Option<usize>, wanted: std::ops::Range<usize>, epoch: u64, scale: impl Fn(usize) -> f32) -> Option<usize> {
        let stale = |p: &usize| self.pages.get(p).is_none_or(|c| c.epoch != epoch || c.scale != scale(*p));
        first.filter(|p| wanted.contains(p)).into_iter().chain(wanted.clone()).find(stale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_results_are_dropped() {
        let mut cache = PageCache::<u32>::default();
        assert_eq!(cache.accept(0, 5, 2.0, 50), None);
        assert_eq!(cache.accept(0, 4, 2.0, 40), Some(40), "older than shown");
        assert_eq!(cache.get(0), Some(&50));
        assert_eq!(cache.accept(0, 7, 2.0, 70), Some(50), "replaced image is handed back");
        assert_eq!(cache.next_stale(None, 0..1, 9, |_| 2.0), Some(0), "behind the layout, still to redo");
        cache.clear(20);
        assert_eq!(cache.accept(0, 8, 2.0, 80), Some(80), "from the closed document");
    }

    #[test]
    fn caret_page_first_and_only_neighbours_kept() {
        let mut cache = PageCache::<u32>::default();
        assert_eq!(cache.next_stale(Some(3), 2..5, 1, |_| 2.0), Some(3));
        for p in 2..5 {
            cache.accept(p, 1, 2.0, p as u32);
        }
        assert_eq!(cache.next_stale(Some(3), 2..5, 1, |_| 2.0), None);
        assert_eq!(cache.next_stale(Some(3), 2..5, 1, |_| 1.0), Some(3), "scale changed");
        let one_page = |p| if p == 4 { 1.0 } else { 2.0 };
        assert_eq!(cache.next_stale(Some(3), 2..5, 1, one_page), Some(4), "each page has its own scale");
        assert_eq!(cache.retain(4..7).len(), 2);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn pixels_become_straight_bgra() {
        let mut px = vec![10, 20, 30, 255, 64, 0, 0, 128];
        to_bgra(&mut px);
        assert_eq!(px, [30, 20, 10, 255, 0, 0, 128, 128]);
    }
}
