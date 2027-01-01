use crate::types::{AxRect, ScreenRect};

const ALMOST_RATIO: f64 = 0.85;

pub(crate) fn visible_frame_to_ax_rect(primary_screen_height: f64, visible: ScreenRect) -> AxRect {
    AxRect {
        x: visible.x,
        y: primary_screen_height - (visible.y + visible.height),
        width: visible.width,
        height: visible.height,
    }
}

pub(crate) fn screen_containing(window: AxRect, screens: &[AxRect]) -> Option<AxRect> {
    if screens.is_empty() || !finite_rect(window) {
        return None;
    }
    let center_x = window.x + window.width * 0.5;
    let center_y = window.y + window.height * 0.5;
    if let Some(screen) = screens
        .iter()
        .copied()
        .find(|screen| contains_point(*screen, center_x, center_y))
    {
        return Some(screen);
    }
    screens
        .iter()
        .copied()
        .filter(|screen| overlap_area(*screen, window) > 0.0)
        .max_by(|left, right| {
            overlap_area(*left, window)
                .partial_cmp(&overlap_area(*right, window))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
}

pub(crate) fn vertical_half(screen: AxRect, right: bool) -> AxRect {
    let (left_width, right_width) = split_length(screen.width);
    if right {
        AxRect {
            x: screen.x + left_width,
            y: screen.y,
            width: right_width,
            height: screen.height,
        }
    } else {
        AxRect {
            x: screen.x,
            y: screen.y,
            width: left_width,
            height: screen.height,
        }
    }
}

pub(crate) fn horizontal_half(screen: AxRect, bottom: bool) -> AxRect {
    let (top_height, bottom_height) = split_length(screen.height);
    if bottom {
        AxRect {
            x: screen.x,
            y: screen.y + top_height,
            width: screen.width,
            height: bottom_height,
        }
    } else {
        AxRect {
            x: screen.x,
            y: screen.y,
            width: screen.width,
            height: top_height,
        }
    }
}

pub(crate) fn quarter(screen: AxRect, right: bool, bottom: bool) -> AxRect {
    let column = vertical_half(screen, right);
    let row = horizontal_half(screen, bottom);
    AxRect {
        x: column.x,
        y: row.y,
        width: column.width,
        height: row.height,
    }
}

pub(crate) fn vertical_third(screen: AxRect, index: usize) -> AxRect {
    let (left, middle, right) = split_thirds(screen.width);
    let (x, width) = match index {
        0 => (screen.x, left),
        1 => (screen.x + left, middle),
        _ => (screen.x + left + middle, right),
    };
    AxRect {
        x,
        y: screen.y,
        width,
        height: screen.height,
    }
}

pub(crate) fn vertical_two_thirds(screen: AxRect, right: bool) -> AxRect {
    let (left, middle, right_width) = split_thirds(screen.width);
    if right {
        AxRect {
            x: screen.x + left,
            y: screen.y,
            width: middle + right_width,
            height: screen.height,
        }
    } else {
        AxRect {
            x: screen.x,
            y: screen.y,
            width: left + middle,
            height: screen.height,
        }
    }
}

pub(crate) fn almost_maximize(screen: AxRect) -> AxRect {
    let width = screen.width * ALMOST_RATIO;
    let height = screen.height * ALMOST_RATIO;
    AxRect {
        x: screen.x + (screen.width - width) * 0.5,
        y: screen.y + (screen.height - height) * 0.5,
        width,
        height,
    }
}

pub(crate) fn center_window(current: AxRect, screen: AxRect) -> AxRect {
    if !finite_rect(current) {
        return current;
    }
    AxRect {
        x: screen.x + (screen.width - current.width) * 0.5,
        y: screen.y + (screen.height - current.height) * 0.5,
        width: current.width,
        height: current.height,
    }
}

pub(crate) fn move_display(
    current: AxRect,
    active: AxRect,
    screens: &[AxRect],
    forward: bool,
) -> AxRect {
    let Some(next) = adjacent_screen(active, screens, forward) else {
        return current;
    };
    map_into_screen(current, active, next)
}

pub(crate) fn snap_for_apply(center: bool, restore: bool, rect: AxRect, bounds: AxRect) -> AxRect {
    if restore {
        return rect;
    }
    let snapped = AxRect {
        x: rect.x.round(),
        y: rect.y.round(),
        width: if center {
            rect.width
        } else {
            rect.width.round().max(1.0)
        },
        height: if center {
            rect.height
        } else {
            rect.height.round().max(1.0)
        },
    };
    if center || !usable_screen(bounds) {
        snapped
    } else {
        contain_visible(snapped, bounds)
    }
}

pub(crate) fn usable_screen(screen: AxRect) -> bool {
    finite_rect(screen) && screen.width > 0.0 && screen.height > 0.0
}

pub(crate) fn finite_rect(rect: AxRect) -> bool {
    rect.x.is_finite() && rect.y.is_finite() && rect.width.is_finite() && rect.height.is_finite()
}

pub(crate) fn rects_near(left: AxRect, right: AxRect, epsilon: f64) -> bool {
    (left.x - right.x).abs() <= epsilon
        && (left.y - right.y).abs() <= epsilon
        && (left.width - right.width).abs() <= epsilon
        && (left.height - right.height).abs() <= epsilon
}

fn split_length(length: f64) -> (f64, f64) {
    if !length.is_finite() || length <= 0.0 {
        return (0.0, 0.0);
    }
    let first = (length * 0.5).floor();
    (first, length - first)
}

fn split_thirds(length: f64) -> (f64, f64, f64) {
    if !length.is_finite() || length <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let part = (length / 3.0).floor();
    (part, part, length - part - part)
}

fn adjacent_screen(active: AxRect, screens: &[AxRect], forward: bool) -> Option<AxRect> {
    if screens.is_empty() {
        return None;
    }
    let index = screens
        .iter()
        .position(|screen| rects_near(*screen, active, 0.5))
        .or_else(|| {
            screens
                .iter()
                .enumerate()
                .max_by(|(_, left), (_, right)| {
                    overlap_area(active, **left)
                        .partial_cmp(&overlap_area(active, **right))
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .map(|(index, _)| index)
        })
        .unwrap_or(0);
    let next = if forward {
        (index + 1) % screens.len()
    } else {
        (index + screens.len() - 1) % screens.len()
    };
    Some(screens[next])
}

fn map_into_screen(current: AxRect, from: AxRect, to: AxRect) -> AxRect {
    if !usable_screen(from) || !usable_screen(to) || !finite_rect(current) {
        return current;
    }
    let rect = AxRect {
        x: to.x + (current.x - from.x) / from.width * to.width,
        y: to.y + (current.y - from.y) / from.height * to.height,
        width: current.width / from.width * to.width,
        height: current.height / from.height * to.height,
    };
    contain_visible(rect, to)
}

fn contain_visible(mut rect: AxRect, screen: AxRect) -> AxRect {
    if !finite_rect(rect) || !usable_screen(screen) {
        return rect;
    }
    if rect.width > screen.width {
        rect.width = screen.width;
    }
    if rect.height > screen.height {
        rect.height = screen.height;
    }
    if rect.width < 0.0 {
        rect.width = 0.0;
    }
    if rect.height < 0.0 {
        rect.height = 0.0;
    }
    if rect.x < screen.x {
        rect.x = screen.x;
    }
    if rect.y < screen.y {
        rect.y = screen.y;
    }
    let max_x = screen.x + screen.width - rect.width;
    let max_y = screen.y + screen.height - rect.height;
    if rect.x > max_x {
        rect.x = max_x;
    }
    if rect.y > max_y {
        rect.y = max_y;
    }
    rect
}

fn contains_point(screen: AxRect, x: f64, y: f64) -> bool {
    x >= screen.x && y >= screen.y && x < screen.x + screen.width && y < screen.y + screen.height
}

fn overlap_area(a: AxRect, b: AxRect) -> f64 {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right - left).max(0.0) * (bottom - top).max(0.0)
}
