use super::*;

fn rows(spans: &[(f32, f32)]) -> Vec<RowSpan> {
    spans
        .iter()
        .map(|(top, bottom)| RowSpan {
            top: *top,
            bottom: *bottom,
        })
        .collect()
}

fn geom(offset_y: f32, spans: &[(f32, f32)]) -> ViewportGeom {
    ViewportGeom {
        offset_y,
        viewport_top: 0.0,
        viewport_bottom: 200.0,
        rows: rows(spans),
    }
}

fn sample_rows() -> Vec<(f32, f32)> {
    (0..8)
        .map(|index| {
            let top = 8.0 + index as f32 * 44.0;
            (top, top + 40.0)
        })
        .collect()
}

#[test]
fn offscreen_selection_jumps_to_the_first_visible_row_for_either_arrow() {
    let laid_out = sample_rows();
    let view = geom(0.0, &laid_out);
    assert!(row_in_view(view.rows[4], &view));
    assert!(!row_in_view(view.rows[5], &view));
    assert_eq!(plan_arrow(7, 8, 1, Some(&view)), 0);
    assert_eq!(plan_arrow(7, 8, -1, Some(&view)), 0);
}

#[test]
fn arrow_steps_when_the_selected_row_is_clipped_but_still_visible() {
    let laid_out = sample_rows();
    let view = geom(0.0, &laid_out);
    let clipped = visible_height(view.rows[4], &view);
    assert!(clipped > VISIBLE_EPSILON_PX);
    assert!(clipped < 40.0);
    assert_eq!(plan_arrow(4, 8, 1, Some(&view)), 5);
    assert_eq!(plan_arrow(4, 8, -1, Some(&view)), 3);
}

#[test]
fn a_subpixel_sliver_is_treated_as_outside_the_viewport() {
    let view = geom(0.0, &[(0.0, 40.0), (199.5, 239.5)]);
    assert!(visible_height(view.rows[1], &view) < VISIBLE_EPSILON_PX);
    assert_eq!(plan_arrow(1, 2, 1, Some(&view)), 0);
    assert_eq!(plan_arrow(1, 2, -1, Some(&view)), 0);
}

#[test]
fn scrolled_list_jumps_back_to_the_first_row_still_on_screen() {
    let view = geom(-200.0, &sample_rows());
    assert!(!row_in_view(view.rows[0], &view));
    let first = first_visible(&view).expect("a row intersects the scrolled viewport");
    assert!(first > 0);
    assert_eq!(plan_arrow(0, 8, 1, Some(&view)), first);
    assert_eq!(plan_arrow(0, 8, -1, Some(&view)), first);
}

#[test]
fn missing_geometry_keeps_the_old_step_and_clamps_the_ends() {
    assert_eq!(plan_arrow(1, 4, 1, None), 2);
    assert_eq!(plan_arrow(1, 4, -1, None), 0);
    assert_eq!(plan_arrow(0, 4, -1, None), 0);
    assert_eq!(plan_arrow(3, 4, 1, None), 3);
    assert_eq!(plan_arrow(9, 4, 1, None), 3);
    assert_eq!(plan_arrow(0, 0, 1, None), 0);
}

#[test]
fn empty_or_unmeasured_viewport_does_not_jump() {
    let empty = ViewportGeom {
        offset_y: -80.0,
        viewport_top: 0.0,
        viewport_bottom: 0.0,
        rows: rows(&[(0.0, 40.0)]),
    };
    assert_eq!(plan_arrow(0, 3, 1, Some(&empty)), 1);
    let no_rows = ViewportGeom {
        offset_y: 0.0,
        viewport_top: 0.0,
        viewport_bottom: 200.0,
        rows: Vec::new(),
    };
    assert_eq!(plan_arrow(1, 3, -1, Some(&no_rows)), 0);
}

#[test]
fn new_results_pin_to_the_top_only_when_selection_returns_to_zero() {
    assert_eq!(
        plan_results_follow(true, false, 4, 0),
        ResultsFollow::PinTop
    );
    assert_eq!(plan_results_follow(true, true, 0, 0), ResultsFollow::PinTop);
    assert_eq!(plan_results_follow(false, true, 0, 0), ResultsFollow::Keep);
    assert_eq!(
        plan_results_follow(true, true, 2, 5),
        ResultsFollow::Reveal(5)
    );
    assert_eq!(
        plan_results_follow(false, true, 2, 5),
        ResultsFollow::Reveal(5)
    );
    assert_eq!(
        plan_results_follow(false, false, 2, 0),
        ResultsFollow::PinTop
    );
}

#[test]
fn reveal_for_an_unrendered_index_is_replayed_when_scroll_handle_is_observed() {
    clear_results_follow();
    RESULTS_SCROLL.with(|slot| *slot.borrow_mut() = None);

    follow_results(ResultsFollow::Reveal(14));
    assert_eq!(
        PENDING_FOLLOW.with(|slot| slot.get()),
        Some(ResultsFollow::Reveal(14))
    );

    let handle = ScrollHandle::new();
    observe(RESULTS_SCROLL_ID, handle.clone());
    assert_eq!(PENDING_FOLLOW.with(|slot| slot.get()), None);

    // Subsequent Keep clears any queued follow without panicking.
    follow_results(ResultsFollow::Keep);
    assert_eq!(PENDING_FOLLOW.with(|slot| slot.get()), None);
    RESULTS_SCROLL.with(|slot| *slot.borrow_mut() = None);
}

#[test]
fn page_and_half_page_scroll_clamps_inside_the_negative_offset_range() {
    let spans: Vec<(f32, f32)> = (0..20)
        .map(|index| {
            let top = index as f32 * 40.0;
            (top, top + 40.0)
        })
        .collect();
    let geom = ViewportGeom {
        offset_y: 0.0,
        viewport_top: 0.0,
        viewport_bottom: 200.0,
        rows: rows(&spans),
    };
    let max_offset_y = 600.0;
    let down = plan_page_scroll(&geom, max_offset_y, 1, 1.0);
    assert_eq!(down.offset_y, -200.0);
    assert_eq!(down.visible_first, 5);
    assert_eq!(down.selected, down.visible_first);
    let half = plan_page_scroll(&geom, max_offset_y, 1, 0.5);
    assert_eq!(half.offset_y, -100.0);
    assert!(half.visible_first > 0 && half.visible_first < down.visible_first);
    let up = plan_page_scroll(&geom, max_offset_y, -1, 1.0);
    assert_eq!(up.offset_y, 0.0);
    assert_eq!(up.visible_first, 0);
    let mut near_bottom = geom.clone();
    near_bottom.offset_y = -550.0;
    let clamped = plan_page_scroll(&near_bottom, max_offset_y, 1, 1.0);
    assert_eq!(clamped.offset_y, -600.0);
    let back = plan_page_scroll(&near_bottom, max_offset_y, -1, 0.5);
    assert_eq!(back.offset_y, -450.0);
}

#[test]
fn preview_scroll_clamps_to_the_same_offset_range() {
    assert_eq!(plan_preview_scroll(0.0, 200.0, 64.0), -64.0);
    assert_eq!(plan_preview_scroll(-180.0, 200.0, 64.0), -200.0);
    assert_eq!(plan_preview_scroll(-20.0, 200.0, -64.0), 0.0);
    assert_eq!(plan_preview_scroll(-40.0, 0.0, 64.0), 0.0);
    scroll_preview_by(64.0);
    assert_eq!(first_visible_index(), 0);
    assert!(!results_geom_ready());
}

#[test]
fn preview_observe_does_not_consume_a_pending_results_follow() {
    clear_results_follow();
    RESULTS_SCROLL.with(|slot| *slot.borrow_mut() = None);
    follow_results(ResultsFollow::Reveal(3));
    observe(PREVIEW_SCROLL_ID, ScrollHandle::new());
    assert_eq!(
        PENDING_FOLLOW.with(|slot| slot.get()),
        Some(ResultsFollow::Reveal(3))
    );
    observe(RESULTS_SCROLL_ID, ScrollHandle::new());
    assert_eq!(PENDING_FOLLOW.with(|slot| slot.get()), None);
}
