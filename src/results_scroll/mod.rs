//! Keyboard follow for the `spark-results` list.
//!
//! GPUI only records direct children of a scrolled element. The results view
//! therefore renders each row as a direct child of that `ScrollArea`. Draki
//! publishes the live [`gpui::ScrollHandle`] by id, and [`observe_id`] stores it
//! for arrow keys and Vim paging.

use std::cell::{Cell, RefCell};

use gpui::{ScrollHandle, point, px};

const RESULTS_SCROLL_ID: &str = "spark-results";
const PREVIEW_SCROLL_ID: &str = "spark-preview-body";
/// A sliver still on screen counts as visible so a row clipped by the edge is not treated as gone.
const VISIBLE_EPSILON_PX: f32 = 1.0;

thread_local! {
    static RESULTS_SCROLL: RefCell<Option<ScrollHandle>> = const { RefCell::new(None) };
    static PREVIEW_SCROLL: RefCell<Option<ScrollHandle>> = const { RefCell::new(None) };
    static PENDING_FOLLOW: Cell<Option<ResultsFollow>> = const { Cell::new(None) };
}

#[cfg(test)]
thread_local! {
    static LAST_FOLLOW: Cell<Option<ResultsFollow>> = const { Cell::new(None) };
}

/// Remembers the scroll handle attached to `id="spark-results"` and replays any
/// follow request that arrived before the newly updated list rendered.
pub fn observe(id: &str, handle: ScrollHandle) {
    if id == RESULTS_SCROLL_ID {
        if let Some(pending) = PENDING_FOLLOW.with(|slot| slot.take()) {
            apply_follow(&handle, pending);
        }
        RESULTS_SCROLL.with(|slot| *slot.borrow_mut() = Some(handle));
    } else if id == PREVIEW_SCROLL_ID {
        PREVIEW_SCROLL.with(|slot| *slot.borrow_mut() = Some(handle));
    }
}

/// Receives the scroll handle Draki just published for `id`.
///
/// The registry is already updated, so a fresh lookup is preferred. The published
/// handle is only a fallback if that lookup misses.
pub fn observe_id(id: &str, published: ScrollHandle) {
    let handle = draki_gpui_core::scroll_handle_by_id(id).unwrap_or(published);
    observe(id, handle);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowSpan {
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ViewportGeom {
    /// GPUI scroll offset. `0` is the top; values become negative as the list moves down.
    pub offset_y: f32,
    pub viewport_top: f32,
    pub viewport_bottom: f32,
    pub rows: Vec<RowSpan>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultsFollow {
    Keep,
    PinTop,
    Reveal(usize),
}

/// How much of `row` currently intersects the viewport, in logical pixels.
pub fn visible_height(row: RowSpan, geom: &ViewportGeom) -> f32 {
    let top = row.top + geom.offset_y;
    let bottom = row.bottom + geom.offset_y;
    let visible_top = top.max(geom.viewport_top);
    let visible_bottom = bottom.min(geom.viewport_bottom);
    (visible_bottom - visible_top).max(0.0)
}

pub fn row_in_view(row: RowSpan, geom: &ViewportGeom) -> bool {
    visible_height(row, geom) > VISIBLE_EPSILON_PX
}

/// Next selected index for an arrow key.
///
/// Off-screen selection jumps to the first row that still intersects the viewport.
/// A row that is only clipped at the edge keeps stepping by one.
pub fn plan_arrow(
    selected: usize,
    len: usize,
    direction: i32,
    geom: Option<&ViewportGeom>,
) -> usize {
    if len == 0 {
        return 0;
    }
    let selected = selected.min(len - 1);
    let Some(geom) = geom else {
        return step_index(selected, len, direction);
    };
    if geom.viewport_bottom - geom.viewport_top <= VISIBLE_EPSILON_PX || geom.rows.is_empty() {
        return step_index(selected, len, direction);
    }
    let visible = geom
        .rows
        .get(selected)
        .is_some_and(|row| row_in_view(*row, geom));
    if !visible && let Some(index) = first_visible(geom) {
        return index.min(len - 1);
    }
    step_index(selected, len, direction)
}

/// Viewport policy after a search snapshot replaces the rows.
pub fn plan_results_follow(
    list_changed: bool,
    id_preserved: bool,
    old_index: usize,
    new_index: usize,
) -> ResultsFollow {
    if !id_preserved || (list_changed && new_index == 0) {
        ResultsFollow::PinTop
    } else if list_changed || new_index != old_index {
        ResultsFollow::Reveal(new_index)
    } else {
        ResultsFollow::Keep
    }
}

pub fn current_geom() -> Option<ViewportGeom> {
    RESULTS_SCROLL.with(|slot| {
        let handle = slot.borrow().clone()?;
        let bounds = handle.bounds();
        let viewport_top = f32::from(bounds.top());
        let viewport_bottom = f32::from(bounds.bottom());
        if viewport_bottom - viewport_top <= VISIBLE_EPSILON_PX || handle.children_count() == 0 {
            return None;
        }
        let mut rows = Vec::with_capacity(handle.children_count());
        for index in 0..handle.children_count() {
            let row = handle.bounds_for_item(index)?;
            rows.push(RowSpan {
                top: f32::from(row.top()),
                bottom: f32::from(row.bottom()),
            });
        }
        if rows.is_empty() {
            return None;
        }
        Some(ViewportGeom {
            offset_y: f32::from(handle.offset().y),
            viewport_top,
            viewport_bottom,
            rows,
        })
    })
}

/// Minimal scroll so `index` is fully visible, including rows that have not been
/// laid out yet when a new directory/search snapshot replaces the list.
pub fn reveal_index(index: usize) {
    PENDING_FOLLOW.with(|slot| slot.set(Some(ResultsFollow::Reveal(index))));
    with_handle(|handle| {
        handle.scroll_to_item(index);
    });
}

#[cfg(test)]
pub fn clear_results_follow() {
    LAST_FOLLOW.with(|slot| slot.set(None));
    PENDING_FOLLOW.with(|slot| slot.set(None));
}

#[cfg(test)]
pub fn take_results_follow() -> Option<ResultsFollow> {
    LAST_FOLLOW.with(|slot| slot.take())
}

pub fn follow_results(follow: ResultsFollow) {
    #[cfg(test)]
    LAST_FOLLOW.with(|slot| slot.set(Some(follow)));
    match follow {
        ResultsFollow::Keep => {
            PENDING_FOLLOW.with(|slot| slot.set(None));
        }
        ResultsFollow::PinTop | ResultsFollow::Reveal(_) => {
            PENDING_FOLLOW.with(|slot| slot.set(Some(follow)));
            with_handle(|handle| apply_follow(handle, follow));
        }
    }
}

fn apply_follow(handle: &ScrollHandle, follow: ResultsFollow) {
    match follow {
        ResultsFollow::Keep => {}
        ResultsFollow::PinTop => pin_top(handle),
        ResultsFollow::Reveal(index) => {
            // GPUI's `ScrollHandle::scroll_to_item` defers to the next prepaint and
            // safely checks `child_bounds.get(index)`, so do not gate on the stale
            // previous frame's `children_count()`.
            handle.scroll_to_item(index);
        }
    }
}

fn pin_top(handle: &ScrollHandle) {
    handle.set_offset(point(px(0.0), px(0.0)));
    // Replace any pending `scroll_to_item` from the previous list. At offset 0 the
    // first row is already in view, so this does not jump the viewport downward.
    handle.scroll_to_item(0);
}

fn with_handle(apply: impl FnOnce(&ScrollHandle)) {
    RESULTS_SCROLL.with(|slot| {
        if let Some(handle) = slot.borrow().as_ref() {
            apply(handle);
        }
    });
}

fn first_visible(geom: &ViewportGeom) -> Option<usize> {
    geom.rows.iter().position(|row| row_in_view(*row, geom))
}

/// First results row that still intersects the viewport. `0` before the list is measured.
pub fn first_visible_index() -> usize {
    current_geom()
        .and_then(|geom| first_visible(&geom))
        .unwrap_or(0)
}

pub fn results_geom_ready() -> bool {
    current_geom().is_some()
}

/// GPUI's scroll offset is `0` at the top and grows negative. `max_offset_y` is the
/// positive extent from [`gpui::ScrollHandle::max_offset`], so the legal range is
/// `-max_offset_y..=0`.
pub fn clamp_scroll_offset(offset_y: f32, max_offset_y: f32) -> f32 {
    offset_y.clamp(-max_offset_y.abs(), 0.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageScrollPlan {
    pub offset_y: f32,
    pub visible_first: usize,
    pub selected: usize,
}

/// Page (`fraction = 1`) or half-page (`fraction = 0.5`) scroll.
/// Positive `direction` moves down (offset becomes more negative).
pub fn plan_page_scroll(
    geom: &ViewportGeom,
    max_offset_y: f32,
    direction: i32,
    fraction: f32,
) -> PageScrollPlan {
    let viewport = (geom.viewport_bottom - geom.viewport_top).max(0.0);
    let magnitude = viewport * fraction.max(0.0);
    let delta = if direction < 0 { magnitude } else { -magnitude };
    let offset_y = clamp_scroll_offset(geom.offset_y + delta, max_offset_y);
    let mut shifted = geom.clone();
    shifted.offset_y = offset_y;
    let visible_first = first_visible(&shifted).unwrap_or(0);
    PageScrollPlan {
        offset_y,
        visible_first,
        selected: visible_first,
    }
}

pub fn plan_preview_scroll(offset_y: f32, max_offset_y: f32, delta_px: f32) -> f32 {
    clamp_scroll_offset(offset_y - delta_px, max_offset_y)
}

/// Applies a page/half-page scroll to `spark-results` when the list has been measured.
pub fn apply_results_page(direction: i32, fraction: f32) -> Option<PageScrollPlan> {
    let geom = current_geom()?;
    let max_offset_y = RESULTS_SCROLL.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|handle| f32::from(handle.max_offset().y))
            .unwrap_or(0.0)
    });
    let plan = plan_page_scroll(&geom, max_offset_y, direction, fraction);
    with_handle(|handle| {
        handle.set_offset(point(handle.offset().x, px(plan.offset_y)));
    });
    Some(plan)
}

/// Scrolls `spark-preview-body` by `delta_px` (positive moves the content down).
pub fn scroll_preview_by(delta_px: f32) {
    PREVIEW_SCROLL.with(|slot| {
        let Some(handle) = slot.borrow().clone() else {
            return;
        };
        let next = plan_preview_scroll(
            f32::from(handle.offset().y),
            f32::from(handle.max_offset().y),
            delta_px,
        );
        handle.set_offset(point(handle.offset().x, px(next)));
    });
}

fn step_index(selected: usize, len: usize, direction: i32) -> usize {
    if direction > 0 {
        (selected + 1).min(len - 1)
    } else if direction < 0 {
        selected.saturating_sub(1)
    } else {
        selected
    }
}

#[cfg(test)]
mod tests;
