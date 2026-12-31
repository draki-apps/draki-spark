//! Snap, center, and move the frontmost window.
//!
//! AppKit `NSScreen` frames use a bottom-left origin on the primary display
//! (Y grows upward). Accessibility `kAXPosition` / `kAXSize` use a top-left
//! origin on that same display (Y grows downward). Layout math runs entirely
//! in the Accessibility space, after [`visible_frame_to_ax_rect`].

#[cfg(any(target_os = "macos", test))]
use std::collections::HashMap;
use std::sync::Mutex;

use spark_core::{ItemAction, ItemKind, PluginActionOutcome, QueryContext, SearchItem};
use tokio_util::sync::CancellationToken;

use crate::util::{self, BuiltinPlugin, ItemDraft};

pub(crate) const META: util::PluginMeta = util::PluginMeta {
    id: "window-manager",
    name: "Window Management",
    description: "Snap, center, maximize, and move the frontmost window",
    trigger: "wm",
    icon_key: "display",
    accent_hex: "#0A84FF",
    category: "System",
    placeholder: "Left half, right half, center, maximize, next display...",
    debounce_ms: 0,
};

const ACCESSIBILITY_URL: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility";
#[cfg(target_os = "macos")]
const ACCESSIBILITY_TOAST: &str = "Allow Spark in Privacy & Security → Accessibility";
#[cfg(any(target_os = "macos", test))]
const ALMOST_RATIO: f64 = 0.85;

/// AppKit rectangle. Origin is the bottom-left, and Y grows upward.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Accessibility rectangle. Origin is the top-left of the primary display, and Y grows downward.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AxRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowLayoutAction {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximize,
    AlmostMaximize,
    Center,
    NextDisplay,
    Restore,
}

impl WindowLayoutAction {
    pub const fn id(self) -> &'static str {
        match self {
            Self::LeftHalf => "left-half",
            Self::RightHalf => "right-half",
            Self::TopHalf => "top-half",
            Self::BottomHalf => "bottom-half",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
            Self::Maximize => "maximize",
            Self::AlmostMaximize => "almost-maximize",
            Self::Center => "center",
            Self::NextDisplay => "next-display",
            Self::Restore => "restore",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::LeftHalf => "Left Half",
            Self::RightHalf => "Right Half",
            Self::TopHalf => "Top Half",
            Self::BottomHalf => "Bottom Half",
            Self::TopLeft => "Top Left",
            Self::TopRight => "Top Right",
            Self::BottomLeft => "Bottom Left",
            Self::BottomRight => "Bottom Right",
            Self::Maximize => "Maximize",
            Self::AlmostMaximize => "Almost Maximize",
            Self::Center => "Center",
            Self::NextDisplay => "Next Display",
            Self::Restore => "Restore Window",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Some(match id.trim().to_ascii_lowercase().as_str() {
            "left-half" => Self::LeftHalf,
            "right-half" => Self::RightHalf,
            "top-half" => Self::TopHalf,
            "bottom-half" => Self::BottomHalf,
            "top-left" => Self::TopLeft,
            "top-right" => Self::TopRight,
            "bottom-left" => Self::BottomLeft,
            "bottom-right" => Self::BottomRight,
            "maximize" => Self::Maximize,
            "almost-maximize" => Self::AlmostMaximize,
            "center" => Self::Center,
            "next-display" => Self::NextDisplay,
            "restore" => Self::Restore,
            _ => return None,
        })
    }
}

struct LayoutSpec {
    action: WindowLayoutAction,
    title: &'static str,
    title_zh: &'static str,
    subtitle: &'static str,
    aliases: &'static [&'static str],
    rank: i64,
}

const LAYOUTS: &[LayoutSpec] = &[
    LayoutSpec {
        action: WindowLayoutAction::LeftHalf,
        title: "Left Half",
        title_zh: "左半屏",
        subtitle: "Fill the left half of the visible screen",
        aliases: &["left", "left half", "left-half", "左半屏"],
        rank: 1_300,
    },
    LayoutSpec {
        action: WindowLayoutAction::RightHalf,
        title: "Right Half",
        title_zh: "右半屏",
        subtitle: "Fill the right half of the visible screen",
        aliases: &["right", "right half", "right-half", "右半屏"],
        rank: 1_290,
    },
    LayoutSpec {
        action: WindowLayoutAction::TopHalf,
        title: "Top Half",
        title_zh: "上半屏",
        subtitle: "Fill the top half of the visible screen",
        aliases: &["top", "top half", "top-half", "上半屏"],
        rank: 1_280,
    },
    LayoutSpec {
        action: WindowLayoutAction::BottomHalf,
        title: "Bottom Half",
        title_zh: "下半屏",
        subtitle: "Fill the bottom half of the visible screen",
        aliases: &["bottom", "bottom half", "bottom-half", "下半屏"],
        rank: 1_270,
    },
    LayoutSpec {
        action: WindowLayoutAction::TopLeft,
        title: "Top Left",
        title_zh: "左上",
        subtitle: "Fill the top-left quarter of the visible screen",
        aliases: &["top left", "top-left", "upper left", "左上", "左上角"],
        rank: 1_260,
    },
    LayoutSpec {
        action: WindowLayoutAction::TopRight,
        title: "Top Right",
        title_zh: "右上",
        subtitle: "Fill the top-right quarter of the visible screen",
        aliases: &["top right", "top-right", "upper right", "右上", "右上角"],
        rank: 1_250,
    },
    LayoutSpec {
        action: WindowLayoutAction::BottomLeft,
        title: "Bottom Left",
        title_zh: "左下",
        subtitle: "Fill the bottom-left quarter of the visible screen",
        aliases: &["bottom left", "bottom-left", "lower left", "左下", "左下角"],
        rank: 1_240,
    },
    LayoutSpec {
        action: WindowLayoutAction::BottomRight,
        title: "Bottom Right",
        title_zh: "右下",
        subtitle: "Fill the bottom-right quarter of the visible screen",
        aliases: &[
            "bottom right",
            "bottom-right",
            "lower right",
            "右下",
            "右下角",
        ],
        rank: 1_230,
    },
    LayoutSpec {
        action: WindowLayoutAction::Maximize,
        title: "Maximize",
        title_zh: "最大化",
        subtitle: "Fill the visible screen, leaving the menu bar and Dock",
        aliases: &[
            "maximize",
            "max",
            "fullscreen",
            "full screen",
            "最大化",
            "全屏",
        ],
        rank: 1_220,
    },
    LayoutSpec {
        action: WindowLayoutAction::AlmostMaximize,
        title: "Almost Maximize",
        title_zh: "居中放大",
        subtitle: "Center the window at 85% of the visible screen",
        aliases: &[
            "almost maximize",
            "almost-maximize",
            "almost",
            "85%",
            "居中放大",
        ],
        rank: 1_210,
    },
    LayoutSpec {
        action: WindowLayoutAction::Center,
        title: "Center",
        title_zh: "居中",
        subtitle: "Keep the size and center it in the visible screen",
        aliases: &["center", "centre", "middle", "居中"],
        rank: 1_200,
    },
    LayoutSpec {
        action: WindowLayoutAction::NextDisplay,
        title: "Next Display",
        title_zh: "下一块屏幕",
        subtitle: "Move to the next display, scaled to stay visible",
        aliases: &[
            "next display",
            "next screen",
            "next monitor",
            "next-display",
            "下一块屏幕",
            "下一屏幕",
            "移到下一块屏幕",
        ],
        rank: 1_190,
    },
    LayoutSpec {
        action: WindowLayoutAction::Restore,
        title: "Restore Window",
        title_zh: "恢复原大小",
        subtitle: "Restore the size and position from before snapping",
        aliases: &[
            "restore",
            "restore window",
            "undo",
            "恢复",
            "恢复原大小",
            "还原",
        ],
        rank: 1_180,
    },
];

/// Frontmost-window layout plugin.
///
/// The host calls [`WindowManagerPlugin::set_target_app`] with the previously
/// focused app before Spark itself becomes active.
pub struct WindowManagerPlugin {
    target_pid: Mutex<Option<i32>>,
    #[cfg(any(target_os = "macos", test))]
    previous_frames: Mutex<HashMap<i32, AxRect>>,
}

impl WindowManagerPlugin {
    pub fn new() -> Self {
        Self {
            target_pid: Mutex::new(None),
            #[cfg(any(target_os = "macos", test))]
            previous_frames: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_target_app(&self, pid: Option<i32>) {
        *util::lock(&self.target_pid) = pid.filter(|pid| *pid > 0);
    }

    #[cfg(any(target_os = "macos", test))]
    pub fn target_app(&self) -> Option<i32> {
        *util::lock(&self.target_pid)
    }

    pub(crate) async fn run_query(
        &self,
        ctx: &QueryContext,
        cancel: &CancellationToken,
    ) -> Vec<SearchItem> {
        if cancel.is_cancelled() {
            return Vec::new();
        }
        let Some((text, triggered)) = accepted_query(ctx) else {
            return Vec::new();
        };
        let items = search_layouts(text, triggered, ctx.limit);
        with_accessibility_guide(items, needs_accessibility_prompt())
    }

    pub(crate) async fn run_execute(
        &self,
        action_id: &str,
        payload: &str,
        cancel: &CancellationToken,
    ) -> anyhow::Result<PluginActionOutcome> {
        if cancel.is_cancelled() {
            anyhow::bail!("cancelled");
        }
        let Some(action) = resolve_action(action_id, payload) else {
            anyhow::bail!("unsupported window action `{action_id}`");
        };
        #[cfg(not(target_os = "macos"))]
        {
            let _ = action;
            Ok(util::outcome(
                "Window management is only supported on macOS",
                false,
            ))
        }
        #[cfg(target_os = "macos")]
        {
            let Some(pid) = self.target_app() else {
                return Ok(util::outcome(
                    "No target application. Focus a window, then open Spark.",
                    false,
                ));
            };
            if !macos::is_process_trusted() {
                return Ok(to_plugin_outcome(guide_move_outcome()));
            }
            let saved = util::lock(&self.previous_frames).get(&pid).copied();
            let moved = if macos::is_main_thread() {
                macos::place_window(pid, action, saved)
            } else {
                let Some(moved) =
                    util::blocking(cancel, move || macos::place_window(pid, action, saved)).await
                else {
                    anyhow::bail!("cancelled");
                };
                moved
            };
            if let Some(update) = moved.memory.as_ref() {
                let mut frames = util::lock(&self.previous_frames);
                commit_layout_memory(&mut frames, update);
            }
            Ok(to_plugin_outcome(moved))
        }
    }
}

impl BuiltinPlugin for WindowManagerPlugin {
    fn meta(&self) -> &'static util::PluginMeta {
        &META
    }

    fn query<'a>(
        &'a self,
        ctx: &'a QueryContext,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Vec<SearchItem>> + Send + 'a>> {
        util::box_future(self.run_query(ctx, cancel))
    }

    fn execute<'a>(
        &'a self,
        action_id: &'a str,
        payload: &'a str,
        cancel: &'a CancellationToken,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<PluginActionOutcome>> + Send + 'a>,
    > {
        util::box_future(self.run_execute(action_id, payload, cancel))
    }
}

/// `primary_screen_height` is the primary display's full frame height in points.
///
/// `visible` is an `NSScreen.visibleFrame` (menu bar and Dock already removed).
/// The returned rectangle is safe to write to `kAXPosition` / `kAXSize`.
#[cfg(any(target_os = "macos", test))]
pub fn visible_frame_to_ax_rect(primary_screen_height: f64, visible: ScreenRect) -> AxRect {
    AxRect {
        x: visible.x,
        y: primary_screen_height - (visible.y + visible.height),
        width: visible.width,
        height: visible.height,
    }
}

/// Pure layout in Accessibility coordinates.
///
/// `active_screen` and `all_screens` are visible frames already converted with
/// [`visible_frame_to_ax_rect`]. [`WindowLayoutAction::Restore`] returns
/// `current`; the pre-snap frame lives in the plugin and is applied by execute.
#[cfg(any(target_os = "macos", test))]
pub fn compute_layout_rect(
    action: WindowLayoutAction,
    current: AxRect,
    active_screen: AxRect,
    all_screens: &[AxRect],
) -> AxRect {
    if action == WindowLayoutAction::Restore || !usable_screen(active_screen) {
        return current;
    }
    match action {
        WindowLayoutAction::LeftHalf => vertical_half(active_screen, false),
        WindowLayoutAction::RightHalf => vertical_half(active_screen, true),
        WindowLayoutAction::TopHalf => horizontal_half(active_screen, false),
        WindowLayoutAction::BottomHalf => horizontal_half(active_screen, true),
        WindowLayoutAction::TopLeft => quarter(active_screen, false, false),
        WindowLayoutAction::TopRight => quarter(active_screen, true, false),
        WindowLayoutAction::BottomLeft => quarter(active_screen, false, true),
        WindowLayoutAction::BottomRight => quarter(active_screen, true, true),
        WindowLayoutAction::Maximize => active_screen,
        WindowLayoutAction::AlmostMaximize => almost_maximize(active_screen),
        WindowLayoutAction::Center => center_window(current, active_screen),
        WindowLayoutAction::NextDisplay => next_display(current, active_screen, all_screens),
        WindowLayoutAction::Restore => current,
    }
}

/// Screen whose visible frame contains the window center, else the greatest overlap.
#[cfg(any(target_os = "macos", test))]
pub fn screen_containing(window: AxRect, screens: &[AxRect]) -> Option<AxRect> {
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

/// True when a global query should route to this plugin.
#[allow(dead_code)]
pub fn matches_layout_query(query: &str) -> bool {
    !search_layouts(query, false, 1).is_empty()
}

#[cfg(any(target_os = "macos", test))]
struct MemoryUpdate {
    pid: i32,
    action: WindowLayoutAction,
    before: AxRect,
    succeeded: bool,
}

#[cfg(target_os = "macos")]
struct MoveOutcome {
    toast: String,
    close: bool,
    open_settings: bool,
    memory: Option<MemoryUpdate>,
}

#[cfg(any(target_os = "macos", test))]
fn commit_layout_memory(frames: &mut HashMap<i32, AxRect>, update: &MemoryUpdate) {
    if !update.succeeded {
        return;
    }
    if update.action == WindowLayoutAction::Restore {
        frames.remove(&update.pid);
        return;
    }
    frames.entry(update.pid).or_insert(update.before);
}

#[cfg(target_os = "macos")]
fn guide_move_outcome() -> MoveOutcome {
    MoveOutcome {
        toast: ACCESSIBILITY_TOAST.to_owned(),
        close: true,
        open_settings: true,
        memory: None,
    }
}

#[cfg(target_os = "macos")]
fn soft_move(toast: &str) -> MoveOutcome {
    MoveOutcome {
        toast: toast.to_owned(),
        close: false,
        open_settings: false,
        memory: None,
    }
}

#[cfg(target_os = "macos")]
fn to_plugin_outcome(moved: MoveOutcome) -> PluginActionOutcome {
    PluginActionOutcome {
        close_launcher: moved.close,
        toast: Some(moved.toast),
        open_url: moved.open_settings.then(|| ACCESSIBILITY_URL.to_owned()),
        ..PluginActionOutcome::default()
    }
}

#[cfg(any(target_os = "macos", test))]
fn moved_toast(action: WindowLayoutAction) -> String {
    if action == WindowLayoutAction::Restore {
        "Restored window".to_owned()
    } else {
        format!("Moved window to {}", action.label())
    }
}

fn resolve_action(action_id: &str, payload: &str) -> Option<WindowLayoutAction> {
    WindowLayoutAction::from_id(action_id).or_else(|| WindowLayoutAction::from_id(payload))
}

fn accepted_query(ctx: &QueryContext) -> Option<(&str, bool)> {
    let trigger = util::normalized_trigger(ctx);
    if let Some(trigger) = trigger
        && !trigger.eq_ignore_ascii_case(META.trigger)
    {
        return None;
    }
    let triggered = trigger.is_some();
    let text = util::search_text(ctx);
    if !triggered && text.is_empty() {
        return None;
    }
    Some((text, triggered))
}

fn needs_accessibility_prompt() -> bool {
    #[cfg(target_os = "macos")]
    {
        !macos::is_process_trusted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

fn search_layouts(query: &str, triggered: bool, limit: usize) -> Vec<SearchItem> {
    let query = query.trim();
    if query.is_empty() {
        if !triggered {
            return Vec::new();
        }
        return util::finalize(
            LAYOUTS
                .iter()
                .map(|spec| layout_item(spec, spec.rank))
                .collect(),
            limit,
        );
    }
    let mut scorer = util::Scorer::new(query);
    let mut items = Vec::new();
    for spec in LAYOUTS {
        let Some(mut score) = score_spec(&mut scorer, spec) else {
            continue;
        };
        if is_exact_query(query, spec) {
            score += 1_000_000;
        }
        items.push(layout_item(spec, score));
    }
    util::finalize(items, limit)
}

fn score_spec(scorer: &mut util::Scorer, spec: &LayoutSpec) -> Option<i64> {
    let mut fields = Vec::with_capacity(5 + spec.aliases.len());
    fields.push(spec.title);
    fields.push(spec.title_zh);
    fields.push(spec.subtitle);
    fields.push(spec.action.id());
    fields.push(spec.action.label());
    fields.extend_from_slice(spec.aliases);
    scorer.score(&fields)
}

fn is_exact_query(query: &str, spec: &LayoutSpec) -> bool {
    spec.title.eq_ignore_ascii_case(query)
        || spec.title_zh == query
        || spec.action.id().eq_ignore_ascii_case(query)
        || spec.action.label().eq_ignore_ascii_case(query)
        || spec
            .aliases
            .iter()
            .any(|alias| alias.eq_ignore_ascii_case(query))
}

fn layout_item(spec: &LayoutSpec, score: i64) -> SearchItem {
    let action_id = spec.action.id();
    util::draft_item(ItemDraft {
        id: format!("window-manager:{action_id}"),
        title: format!("{} / {}", spec.title, spec.title_zh),
        subtitle: spec.subtitle.to_owned(),
        kind: ItemKind::SystemCommand,
        icon_key: "display".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Window".to_owned()),
        score,
        primary: ItemAction::ExecutePlugin {
            plugin_id: META.id.to_owned(),
            action_id: action_id.to_owned(),
            payload: String::new(),
        },
        secondary: Vec::new(),
    })
}

fn accessibility_guide_item() -> SearchItem {
    util::draft_item(ItemDraft {
        id: "window-manager:accessibility".to_owned(),
        title: "Enable Accessibility Access".to_owned(),
        subtitle: "Open Privacy & Security → Accessibility, then allow Spark".to_owned(),
        kind: ItemKind::SystemSetting,
        icon_key: "display".to_owned(),
        path: None,
        preview_text: None,
        badge: Some("Access".to_owned()),
        score: 3_000_000,
        primary: ItemAction::OpenUrl {
            url: ACCESSIBILITY_URL.to_owned(),
        },
        secondary: Vec::new(),
    })
}

fn with_accessibility_guide(mut items: Vec<SearchItem>, needed: bool) -> Vec<SearchItem> {
    if needed && !items.is_empty() {
        items.insert(0, accessibility_guide_item());
    }
    items
}

#[cfg(any(target_os = "macos", test))]
fn usable_screen(screen: AxRect) -> bool {
    finite_rect(screen) && screen.width > 0.0 && screen.height > 0.0
}

#[cfg(any(target_os = "macos", test))]
fn finite_rect(rect: AxRect) -> bool {
    rect.x.is_finite() && rect.y.is_finite() && rect.width.is_finite() && rect.height.is_finite()
}

#[cfg(any(target_os = "macos", test))]
fn split_length(length: f64) -> (f64, f64) {
    if !length.is_finite() || length <= 0.0 {
        return (0.0, 0.0);
    }
    let first = (length * 0.5).floor();
    (first, length - first)
}

#[cfg(any(target_os = "macos", test))]
fn vertical_half(screen: AxRect, right: bool) -> AxRect {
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

#[cfg(any(target_os = "macos", test))]
fn horizontal_half(screen: AxRect, bottom: bool) -> AxRect {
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

#[cfg(any(target_os = "macos", test))]
fn quarter(screen: AxRect, right: bool, bottom: bool) -> AxRect {
    let column = vertical_half(screen, right);
    let row = horizontal_half(screen, bottom);
    AxRect {
        x: column.x,
        y: row.y,
        width: column.width,
        height: row.height,
    }
}

#[cfg(any(target_os = "macos", test))]
fn almost_maximize(screen: AxRect) -> AxRect {
    let width = screen.width * ALMOST_RATIO;
    let height = screen.height * ALMOST_RATIO;
    AxRect {
        x: screen.x + (screen.width - width) * 0.5,
        y: screen.y + (screen.height - height) * 0.5,
        width,
        height,
    }
}

#[cfg(any(target_os = "macos", test))]
fn center_window(current: AxRect, screen: AxRect) -> AxRect {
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

#[cfg(any(target_os = "macos", test))]
fn next_display(current: AxRect, active: AxRect, screens: &[AxRect]) -> AxRect {
    let Some(next) = next_screen(active, screens) else {
        return current;
    };
    map_into_screen(current, active, next)
}

#[cfg(any(target_os = "macos", test))]
fn next_screen(active: AxRect, screens: &[AxRect]) -> Option<AxRect> {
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
    Some(screens[(index + 1) % screens.len()])
}

#[cfg(any(target_os = "macos", test))]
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

#[cfg(any(target_os = "macos", test))]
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

#[cfg(any(target_os = "macos", test))]
fn contains_point(screen: AxRect, x: f64, y: f64) -> bool {
    x >= screen.x && y >= screen.y && x < screen.x + screen.width && y < screen.y + screen.height
}

#[cfg(any(target_os = "macos", test))]
fn overlap_area(a: AxRect, b: AxRect) -> f64 {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right - left).max(0.0) * (bottom - top).max(0.0)
}

#[cfg(any(target_os = "macos", test))]
fn rects_near(left: AxRect, right: AxRect, epsilon: f64) -> bool {
    (left.x - right.x).abs() <= epsilon
        && (left.y - right.y).abs() <= epsilon
        && (left.width - right.width).abs() <= epsilon
        && (left.height - right.height).abs() <= epsilon
}

#[cfg(target_os = "macos")]
fn snap_for_apply(action: WindowLayoutAction, rect: AxRect, bounds: AxRect) -> AxRect {
    if action == WindowLayoutAction::Restore {
        return rect;
    }
    let snapped = AxRect {
        x: rect.x.round(),
        y: rect.y.round(),
        width: if action == WindowLayoutAction::Center {
            rect.width
        } else {
            rect.width.round().max(1.0)
        },
        height: if action == WindowLayoutAction::Center {
            rect.height
        } else {
            rect.height.round().max(1.0)
        },
    };
    if action == WindowLayoutAction::Center || !usable_screen(bounds) {
        snapped
    } else {
        contain_visible(snapped, bounds)
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ffi::{CString, c_char, c_void};

    use super::{
        AxRect, MemoryUpdate, MoveOutcome, ScreenRect, WindowLayoutAction, guide_move_outcome,
        moved_toast, screen_containing, snap_for_apply, soft_move, usable_screen,
    };

    const AX_CGPOINT: u32 = 1;
    const AX_CGSIZE: u32 = 2;
    const AX_API_DISABLED: i32 = -25211;
    const AX_TIMEOUT_SECONDS: f32 = 1.5;
    const CF_UTF8: u32 = 0x0800_0100;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    const _: () = assert!(std::mem::size_of::<CGRect>() == 32);
    const _: () = assert!(std::mem::align_of::<CGRect>() == 8);

    struct RawScreen {
        frame: ScreenRect,
        visible: ScreenRect,
    }

    struct CfType(*mut c_void);

    impl Drop for CfType {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe { CFRelease(self.0.cast_const()) };
            self.0 = std::ptr::null_mut();
        }
    }

    struct AutoreleasePool(*mut c_void);

    impl AutoreleasePool {
        fn new() -> Self {
            Self(unsafe { objc_autoreleasePoolPush() })
        }
    }

    impl Drop for AutoreleasePool {
        fn drop(&mut self) {
            if !(!self.0.is_null()) {
                return;
            }
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }

    enum AxSet {
        Ok,
        Untrusted,
        Failed,
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXUIElementCreateApplication(pid: i32) -> *mut c_void;
        fn AXUIElementCopyAttributeValue(
            element: *mut c_void,
            attribute: *const c_void,
            value: *mut *const c_void,
        ) -> i32;
        fn AXUIElementSetAttributeValue(
            element: *mut c_void,
            attribute: *const c_void,
            value: *const c_void,
        ) -> i32;
        fn AXUIElementSetMessagingTimeout(element: *mut c_void, timeout_seconds: f32) -> i32;
        fn AXValueCreate(kind: u32, value: *const c_void) -> *mut c_void;
        fn AXValueGetType(value: *mut c_void) -> u32;
        fn AXValueGetValue(value: *mut c_void, kind: u32, out: *mut c_void) -> u8;
        fn AXValueGetTypeID() -> usize;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanFalse: *const c_void;
        fn CFStringCreateWithCString(
            allocator: *const c_void,
            text: *const c_char,
            encoding: u32,
        ) -> *mut c_void;
        fn CFRelease(value: *const c_void);
        fn CFRetain(value: *const c_void) -> *const c_void;
        fn CFGetTypeID(value: *const c_void) -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFBooleanGetTypeID() -> usize;
        fn CFBooleanGetValue(value: *const c_void) -> u8;
        fn CFArrayGetCount(array: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(array: *const c_void, index: isize) -> *const c_void;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> CGRect;
    }

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSAppKitVersionNumber: f64;
    }

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        fn pthread_main_np() -> i32;
        static _dispatch_main_q: c_void;
        #[cfg_attr(test, allow(dead_code))]
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    pub(super) fn is_process_trusted() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    pub(super) fn is_main_thread() -> bool {
        unsafe { pthread_main_np() != 0 }
    }

    pub(super) fn place_window(
        pid: i32,
        action: WindowLayoutAction,
        saved: Option<AxRect>,
    ) -> MoveOutcome {
        if is_main_thread() {
            return place_window_main(pid, action, saved);
        }
        #[cfg(test)]
        {
            place_window_main(pid, action, saved)
        }
        #[cfg(not(test))]
        {
            hop_to_main(pid, action, saved)
        }
    }

    #[cfg(not(test))]
    fn hop_to_main(pid: i32, action: WindowLayoutAction, saved: Option<AxRect>) -> MoveOutcome {
        struct Slot {
            run: Option<Box<dyn FnOnce() -> MoveOutcome + Send>>,
            result: Option<MoveOutcome>,
        }

        unsafe extern "C" fn trampoline(context: *mut c_void) {
            if context.is_null() {
                return;
            }
            let slot = unsafe { &mut *context.cast::<Slot>() };
            if let Some(run) = slot.run.take() {
                slot.result = Some(run());
            }
        }

        let mut slot = Slot {
            run: Some(Box::new(move || place_window_main(pid, action, saved))),
            result: None,
        };
        unsafe {
            let queue: *mut c_void = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
            if !queue.is_null() {
                dispatch_sync_f(queue, (&mut slot as *mut Slot).cast(), trampoline);
            }
        }
        slot.result
            .unwrap_or_else(|| soft_move("Couldn't move the window"))
    }

    fn place_window_main(
        pid: i32,
        action: WindowLayoutAction,
        saved: Option<AxRect>,
    ) -> MoveOutcome {
        let _pool = AutoreleasePool::new();
        if !is_process_trusted() {
            return guide_move_outcome();
        }
        if pid <= 0 {
            return soft_move("No target application. Focus a window, then open Spark.");
        }
        let Some(app) = app_element(pid) else {
            return soft_move("Couldn't find a window for the previous application");
        };
        let Some(window) = target_window(&app) else {
            return soft_move("Couldn't find a window for the previous application");
        };
        let Some(current) = window_frame(&window) else {
            return soft_move("Couldn't read the window frame");
        };
        let screens = visible_ax_screens();
        if screens.is_empty() && action != WindowLayoutAction::Restore {
            return soft_move("Couldn't read the screen layout");
        }
        let active = screen_containing(current, &screens).unwrap_or(current);
        let (target, missing_restore) = if action == WindowLayoutAction::Restore {
            match saved {
                Some(saved) => (saved, false),
                None => (current, true),
            }
        } else {
            (
                super::compute_layout_rect(action, current, active, &screens),
                false,
            )
        };
        if missing_restore {
            return soft_move("No saved window frame to restore");
        }
        let bounds = if action == WindowLayoutAction::NextDisplay {
            screen_containing(target, &screens).unwrap_or(active)
        } else {
            active
        };
        let applied = snap_for_apply(action, target, bounds);
        unminimize(&window);
        match assign_frame(&window, applied) {
            AxSet::Untrusted => guide_move_outcome(),
            AxSet::Ok => MoveOutcome {
                toast: moved_toast(action),
                close: true,
                open_settings: false,
                memory: Some(MemoryUpdate {
                    pid,
                    action,
                    before: current,
                    succeeded: true,
                }),
            },
            AxSet::Failed => {
                let _ = applied;
                MoveOutcome {
                    toast: "Couldn't move the window".to_owned(),
                    close: false,
                    open_settings: false,
                    memory: Some(MemoryUpdate {
                        pid,
                        action,
                        before: current,
                        succeeded: false,
                    }),
                }
            }
        }
    }

    fn app_element(pid: i32) -> Option<CfType> {
        let element = unsafe { AXUIElementCreateApplication(pid) };
        if element.is_null() {
            return None;
        }
        let _ = unsafe { AXUIElementSetMessagingTimeout(element, AX_TIMEOUT_SECONDS) };
        Some(CfType(element))
    }

    fn target_window(app: &CfType) -> Option<CfType> {
        for name in ["AXFocusedWindow", "AXMain"] {
            if let Some(window) = copy_attribute(app, name)
                && !is_minimized(&window)
            {
                return Some(window);
            }
        }
        if let Some(list) = copy_attribute(app, "AXWindows")
            && let Some(window) = window_from_array(&list)
        {
            return Some(window);
        }
        for name in ["AXFocusedWindow", "AXMain"] {
            if let Some(window) = copy_attribute(app, name) {
                return Some(window);
            }
        }
        None
    }

    fn window_from_array(list: &CfType) -> Option<CfType> {
        if !is_array(list.0) {
            return None;
        }
        let count = unsafe { CFArrayGetCount(list.0.cast_const()) };
        if count <= 0 {
            return None;
        }
        let count = count.min(64);
        let mut minimized = None;
        for index in 0..count {
            let raw = unsafe { CFArrayGetValueAtIndex(list.0.cast_const(), index) };
            if raw.is_null() {
                continue;
            }
            unsafe {
                CFRetain(raw);
            }
            let window = CfType(raw.cast_mut());
            if is_minimized(&window) {
                if minimized.is_none() {
                    minimized = Some(window);
                }
                continue;
            }
            return Some(window);
        }
        minimized
    }

    fn is_minimized(window: &CfType) -> bool {
        copy_attribute(window, "AXMinimized").is_some_and(|flag| cf_bool(&flag) == Some(true))
    }

    fn unminimize(window: &CfType) {
        if !is_minimized(window) {
            return;
        }
        let Some(name) = cf_string("AXMinimized") else {
            return;
        };
        unsafe {
            AXUIElementSetAttributeValue(window.0, name.0.cast_const(), kCFBooleanFalse);
        }
    }

    fn window_frame(window: &CfType) -> Option<AxRect> {
        let _ = unsafe { AXUIElementSetMessagingTimeout(window.0, AX_TIMEOUT_SECONDS) };
        let position = copy_attribute(window, "AXPosition")?;
        let size = copy_attribute(window, "AXSize")?;
        let point = ax_point(&position)?;
        let size = ax_size(&size)?;
        let rect = AxRect {
            x: point.x,
            y: point.y,
            width: size.width,
            height: size.height,
        };
        if usable_screen(rect) {
            Some(rect)
        } else {
            None
        }
    }

    /// Set size, then position, then size again so a cross-display move is not clamped.
    fn assign_frame(window: &CfType, rect: AxRect) -> AxSet {
        let first = set_size(window, rect.width, rect.height);
        if matches!(first, AxSet::Untrusted) {
            return first;
        }
        let moved = set_position(window, rect.x, rect.y);
        if matches!(moved, AxSet::Untrusted) {
            return moved;
        }
        let second = set_size(window, rect.width, rect.height);
        if matches!(second, AxSet::Untrusted) {
            return second;
        }
        if matches!(moved, AxSet::Ok) && matches!(second, AxSet::Ok) {
            return AxSet::Ok;
        }
        if window_frame(window).is_some_and(|after| super::rects_near(after, rect, 8.0)) {
            AxSet::Ok
        } else {
            AxSet::Failed
        }
    }

    fn set_position(window: &CfType, x: f64, y: f64) -> AxSet {
        let Some(value) = ax_point_value(x, y) else {
            return AxSet::Failed;
        };
        set_attribute(window, "AXPosition", &value)
    }

    fn set_size(window: &CfType, width: f64, height: f64) -> AxSet {
        let Some(value) = ax_size_value(width, height) else {
            return AxSet::Failed;
        };
        set_attribute(window, "AXSize", &value)
    }

    fn set_attribute(window: &CfType, name: &str, value: &CfType) -> AxSet {
        let Some(attribute) = cf_string(name) else {
            return AxSet::Failed;
        };
        let err = unsafe {
            AXUIElementSetAttributeValue(window.0, attribute.0.cast_const(), value.0.cast_const())
        };
        interpret(err)
    }

    fn interpret(err: i32) -> AxSet {
        if err == 0 {
            AxSet::Ok
        } else if err == AX_API_DISABLED {
            AxSet::Untrusted
        } else {
            AxSet::Failed
        }
    }

    fn visible_ax_screens() -> Vec<AxRect> {
        let screens = appkit_screens();
        let Some(height) = primary_screen_height(&screens) else {
            return Vec::new();
        };
        screens
            .into_iter()
            .filter(|screen| screen.visible.width > 1.0 && screen.visible.height > 1.0)
            .map(|screen| super::visible_frame_to_ax_rect(height, screen.visible))
            .filter(|rect| usable_screen(*rect))
            .collect()
    }

    fn primary_screen_height(screens: &[RawScreen]) -> Option<f64> {
        if let Some(screen) = screens.iter().find(|screen| {
            screen.frame.x.abs() <= 0.5 && screen.frame.y.abs() <= 0.5 && screen.frame.height > 1.0
        }) {
            return Some(screen.frame.height);
        }
        cg_primary_height().or_else(|| {
            screens
                .first()
                .filter(|screen| screen.frame.height > 1.0)
                .map(|screen| screen.frame.height)
        })
    }

    pub(super) fn cg_primary_height() -> Option<f64> {
        unsafe {
            let bounds = CGDisplayBounds(CGMainDisplayID());
            if bounds.size.height.is_finite() && bounds.size.height > 1.0 {
                Some(bounds.size.height)
            } else {
                None
            }
        }
    }

    fn appkit_screens() -> Vec<RawScreen> {
        unsafe {
            let _version = NSAppKitVersionNumber;
            let class = objc_getClass(c"NSScreen".as_ptr());
            if class.is_null() {
                return Vec::new();
            }
            let screens = msg0(class, selector(c"screens"));
            if screens.is_null() {
                return Vec::new();
            }
            let count = msg_usize(screens, selector(c"count")).min(32);
            let frame_sel = selector(c"frame");
            let visible_sel = selector(c"visibleFrame");
            let index_sel = selector(c"objectAtIndex:");
            let mut out = Vec::with_capacity(count);
            for index in 0..count {
                let screen = msg_index(screens, index_sel, index);
                let Some(frame) = read_ns_rect(screen, frame_sel) else {
                    continue;
                };
                let Some(visible) = read_ns_rect(screen, visible_sel) else {
                    continue;
                };
                out.push(RawScreen { frame, visible });
            }
            out
        }
    }

    fn read_ns_rect(screen: *mut c_void, sel: *const c_void) -> Option<ScreenRect> {
        if screen.is_null() {
            return None;
        }
        let rect = unsafe { msg_send_rect(screen, sel) };
        let parsed = ScreenRect {
            x: rect.origin.x,
            y: rect.origin.y,
            width: rect.size.width,
            height: rect.size.height,
        };
        if parsed.x.is_finite()
            && parsed.y.is_finite()
            && parsed.width.is_finite()
            && parsed.height.is_finite()
            && parsed.width >= 0.0
            && parsed.height >= 0.0
        {
            Some(parsed)
        } else {
            None
        }
    }

    fn copy_attribute(element: &CfType, name: &str) -> Option<CfType> {
        if element.0.is_null() {
            return None;
        }
        let attribute = cf_string(name)?;
        let mut value: *const c_void = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyAttributeValue(element.0, attribute.0.cast_const(), &mut value)
        };
        if err != 0 || value.is_null() {
            if !value.is_null() {
                unsafe { CFRelease(value) };
            }
            return None;
        }
        Some(CfType(value.cast_mut()))
    }

    fn cf_string(text: &str) -> Option<CfType> {
        let Ok(c_text) = CString::new(text) else {
            return None;
        };
        let ptr = unsafe { CFStringCreateWithCString(std::ptr::null(), c_text.as_ptr(), CF_UTF8) };
        if ptr.is_null() {
            None
        } else {
            Some(CfType(ptr))
        }
    }

    fn is_array(value: *mut c_void) -> bool {
        !value.is_null() && unsafe { CFGetTypeID(value.cast_const()) == CFArrayGetTypeID() }
    }

    fn cf_bool(value: &CfType) -> Option<bool> {
        if value.0.is_null() {
            return None;
        }
        unsafe {
            if CFGetTypeID(value.0.cast_const()) != CFBooleanGetTypeID() {
                return None;
            }
            Some(CFBooleanGetValue(value.0.cast_const()) != 0)
        }
    }

    fn ax_point(value: &CfType) -> Option<CGPoint> {
        ax_get(value, AX_CGPOINT)
    }

    fn ax_size(value: &CfType) -> Option<CGSize> {
        ax_get(value, AX_CGSIZE)
    }

    fn ax_get<T: Copy>(value: &CfType, kind: u32) -> Option<T> {
        if value.0.is_null() || !is_ax_value(value.0) {
            return None;
        }
        unsafe {
            if AXValueGetType(value.0) != kind {
                return None;
            }
            let mut out = std::mem::zeroed::<T>();
            let ok = AXValueGetValue(value.0, kind, &mut out as *mut T as *mut c_void);
            if ok == 0 { None } else { Some(out) }
        }
    }

    fn is_ax_value(value: *mut c_void) -> bool {
        !value.is_null() && unsafe { CFGetTypeID(value.cast_const()) == AXValueGetTypeID() }
    }

    fn ax_point_value(x: f64, y: f64) -> Option<CfType> {
        let point = CGPoint { x, y };
        ax_create(AX_CGPOINT, &point as *const CGPoint as *const c_void)
    }

    fn ax_size_value(width: f64, height: f64) -> Option<CfType> {
        let size = CGSize { width, height };
        ax_create(AX_CGSIZE, &size as *const CGSize as *const c_void)
    }

    fn ax_create(kind: u32, value: *const c_void) -> Option<CfType> {
        let created = unsafe { AXValueCreate(kind, value) };
        if created.is_null() {
            None
        } else {
            Some(CfType(created))
        }
    }

    unsafe fn selector(name: &std::ffi::CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn msg0(recv: *mut c_void, sel: *const c_void) -> *mut c_void {
        if recv.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel)
        }
    }

    unsafe fn msg_usize(recv: *mut c_void, sel: *const c_void) -> usize {
        if recv.is_null() {
            return 0;
        }
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> usize;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel)
        }
    }

    unsafe fn msg_index(recv: *mut c_void, sel: *const c_void, index: usize) -> *mut c_void {
        if recv.is_null() {
            return std::ptr::null_mut();
        }
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void, usize) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel, index)
        }
    }

    #[cfg(target_arch = "aarch64")]
    unsafe fn msg_send_rect(recv: *mut c_void, sel: *const c_void) -> CGRect {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> CGRect;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, sel)
        }
    }

    #[cfg(target_arch = "x86_64")]
    unsafe fn msg_send_rect(recv: *mut c_void, sel: *const c_void) -> CGRect {
        unsafe extern "C" {
            fn objc_msgSend_stret(rect: *mut CGRect, recv: *mut c_void, sel: *const c_void);
        }
        unsafe {
            let mut rect = std::mem::zeroed::<CGRect>();
            objc_msgSend_stret(&mut rect, recv, sel);
            rect
        }
    }

    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    unsafe fn msg_send_rect(_recv: *mut c_void, _sel: *const c_void) -> CGRect {
        CGRect {
            origin: CGPoint { x: 0.0, y: 0.0 },
            size: CGSize {
                width: 0.0,
                height: 0.0,
            },
        }
    }

    #[cfg(test)]
    mod link_tests {
        use super::*;

        #[test]
        fn links_accessibility_core_graphics_and_appkit() {
            let _trusted = is_process_trusted();
            if let Some(height) = cg_primary_height() {
                assert!(height > 1.0);
            }
            assert!(unsafe { NSAppKitVersionNumber } > 0.0);
            assert!(!unsafe { kCFBooleanFalse }.is_null());
            assert_eq!(std::mem::size_of::<CGRect>(), 32);
        }

        #[test]
        fn main_queue_symbol_is_libdispatch_data_not_an_inline() {
            let queue = std::ptr::addr_of!(super::_dispatch_main_q);
            assert!(!queue.is_null());
            let _ = is_main_thread();
        }
    }
}

#[cfg(test)]
mod tests {
    use spark_core::{ItemAction, ItemKind, QueryContext};
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::util::BuiltinPlugin;

    fn assert_rect(actual: AxRect, expected: AxRect) {
        let epsilon = 1e-6;
        assert!(
            (actual.x - expected.x).abs() < epsilon
                && (actual.y - expected.y).abs() < epsilon
                && (actual.width - expected.width).abs() < epsilon
                && (actual.height - expected.height).abs() < epsilon,
            "rect {actual:?} != {expected:?}"
        );
    }

    fn primary() -> AxRect {
        AxRect {
            x: 0.0,
            y: 24.0,
            width: 1920.0,
            height: 1056.0,
        }
    }

    fn right_screen() -> AxRect {
        AxRect {
            x: 1920.0,
            y: 180.0,
            width: 1440.0,
            height: 900.0,
        }
    }

    fn left_screen() -> AxRect {
        AxRect {
            x: -1440.0,
            y: 180.0,
            width: 1440.0,
            height: 900.0,
        }
    }

    fn dummy() -> AxRect {
        AxRect {
            x: 1.0,
            y: 2.0,
            width: 3.0,
            height: 4.0,
        }
    }

    fn ctx(trigger: Option<&str>, terms: &str, raw: &str) -> QueryContext {
        QueryContext {
            generation: 7,
            raw_query: raw.to_owned(),
            trigger: trigger.map(str::to_owned),
            terms: terms.to_owned(),
            limit: 20,
        }
    }

    #[test]
    fn metadata_matches_the_window_manager_contract() {
        assert_eq!(META.id, "window-manager");
        assert_eq!(META.name, "Window Management");
        assert_eq!(META.trigger, "wm");
        assert_eq!(META.icon_key, "display");
        assert_eq!(META.accent_hex, "#0A84FF");
        assert_eq!(META.category, "System");
        assert_eq!(
            META.placeholder,
            "Left half, right half, center, maximize, next display..."
        );
        assert_eq!(META.debounce_ms, 0);
        assert_eq!(WindowManagerPlugin::new().meta().id, "window-manager");
        assert_eq!(LAYOUTS.len(), 13);
        for spec in LAYOUTS {
            assert_eq!(spec.action.label(), spec.title);
            assert_eq!(
                spec.action.id(),
                WindowLayoutAction::from_id(spec.action.id()).unwrap().id()
            );
        }
    }

    #[test]
    fn converts_appkit_visible_frames_to_accessibility_space() {
        let height = 1080.0;
        let bottom_dock = visible_frame_to_ax_rect(
            height,
            ScreenRect {
                x: 0.0,
                y: 70.0,
                width: 1920.0,
                height: 986.0,
            },
        );
        assert_rect(
            bottom_dock,
            AxRect {
                x: 0.0,
                y: 24.0,
                width: 1920.0,
                height: 986.0,
            },
        );
        let maximized = compute_layout_rect(
            WindowLayoutAction::Maximize,
            dummy(),
            bottom_dock,
            &[bottom_dock],
        );
        assert_rect(maximized, bottom_dock);
        assert!(maximized.y >= 24.0);
        assert!(maximized.y + maximized.height <= 1010.0 + 1e-6);

        let left_dock = visible_frame_to_ax_rect(
            height,
            ScreenRect {
                x: 80.0,
                y: 0.0,
                width: 1840.0,
                height: 1056.0,
            },
        );
        assert_rect(
            left_dock,
            AxRect {
                x: 80.0,
                y: 24.0,
                width: 1840.0,
                height: 1056.0,
            },
        );
        let right_dock = visible_frame_to_ax_rect(
            height,
            ScreenRect {
                x: 0.0,
                y: 0.0,
                width: 1840.0,
                height: 1056.0,
            },
        );
        assert_rect(
            right_dock,
            AxRect {
                x: 0.0,
                y: 24.0,
                width: 1840.0,
                height: 1056.0,
            },
        );
        assert!((right_dock.x + right_dock.width) <= 1840.0 + 1e-6);

        assert_rect(
            visible_frame_to_ax_rect(
                height,
                ScreenRect {
                    x: 1920.0,
                    y: 0.0,
                    width: 1440.0,
                    height: 900.0,
                },
            ),
            right_screen(),
        );
        assert_rect(
            visible_frame_to_ax_rect(
                height,
                ScreenRect {
                    x: -1440.0,
                    y: 0.0,
                    width: 1440.0,
                    height: 900.0,
                },
            ),
            left_screen(),
        );
        assert_rect(
            visible_frame_to_ax_rect(
                height,
                ScreenRect {
                    x: 0.0,
                    y: 1080.0,
                    width: 1440.0,
                    height: 900.0,
                },
            ),
            AxRect {
                x: 0.0,
                y: -900.0,
                width: 1440.0,
                height: 900.0,
            },
        );
        assert_rect(
            visible_frame_to_ax_rect(
                height,
                ScreenRect {
                    x: 0.0,
                    y: -900.0,
                    width: 1440.0,
                    height: 900.0,
                },
            ),
            AxRect {
                x: 0.0,
                y: 1080.0,
                width: 1440.0,
                height: 900.0,
            },
        );
    }

    #[test]
    fn halves_and_quarters_tile_every_visible_edge() {
        let screens = [
            primary(),
            left_screen(),
            right_screen(),
            AxRect {
                x: 0.0,
                y: -900.0,
                width: 1440.0,
                height: 900.0,
            },
            AxRect {
                x: 0.0,
                y: 1080.0,
                width: 1440.0,
                height: 900.0,
            },
            AxRect {
                x: 80.0,
                y: 24.0,
                width: 1840.0,
                height: 1056.0,
            },
            AxRect {
                x: 0.0,
                y: 24.0,
                width: 1840.0,
                height: 1056.0,
            },
            AxRect {
                x: 0.0,
                y: 24.0,
                width: 1920.0,
                height: 986.0,
            },
            AxRect {
                x: 10.0,
                y: -20.0,
                width: 1001.0,
                height: 501.0,
            },
        ];
        for screen in screens {
            let left =
                compute_layout_rect(WindowLayoutAction::LeftHalf, dummy(), screen, &[screen]);
            let right =
                compute_layout_rect(WindowLayoutAction::RightHalf, dummy(), screen, &[screen]);
            let top = compute_layout_rect(WindowLayoutAction::TopHalf, dummy(), screen, &[screen]);
            let bottom =
                compute_layout_rect(WindowLayoutAction::BottomHalf, dummy(), screen, &[screen]);
            let top_left =
                compute_layout_rect(WindowLayoutAction::TopLeft, dummy(), screen, &[screen]);
            let top_right =
                compute_layout_rect(WindowLayoutAction::TopRight, dummy(), screen, &[screen]);
            let bottom_left =
                compute_layout_rect(WindowLayoutAction::BottomLeft, dummy(), screen, &[screen]);
            let bottom_right =
                compute_layout_rect(WindowLayoutAction::BottomRight, dummy(), screen, &[screen]);
            assert!((left.x - screen.x).abs() < 1e-6, "{screen:?}");
            assert!((left.y - screen.y).abs() < 1e-6);
            assert!((left.height - screen.height).abs() < 1e-6);
            assert!((right.y - screen.y).abs() < 1e-6);
            assert!((right.height - screen.height).abs() < 1e-6);
            assert!((left.width + right.width - screen.width).abs() < 1e-6);
            assert!((right.x - (left.x + left.width)).abs() < 1e-6);
            assert!((right.x + right.width - (screen.x + screen.width)).abs() < 1e-6);
            assert!((top.x - screen.x).abs() < 1e-6);
            assert!((top.width - screen.width).abs() < 1e-6);
            assert!((bottom.width - screen.width).abs() < 1e-6);
            assert!((top.height + bottom.height - screen.height).abs() < 1e-6);
            assert!((bottom.y - (top.y + top.height)).abs() < 1e-6);
            assert!((bottom.y + bottom.height - (screen.y + screen.height)).abs() < 1e-6);
            assert!(
                (top_left.x - left.x).abs() < 1e-6 && (top_left.width - left.width).abs() < 1e-6
            );
            assert!((top_right.x - right.x).abs() < 1e-6);
            assert!((bottom_left.y - bottom.y).abs() < 1e-6);
            assert!((bottom_right.x + bottom_right.width - (screen.x + screen.width)).abs() < 1e-6);
            assert!(
                (bottom_right.y + bottom_right.height - (screen.y + screen.height)).abs() < 1e-6
            );
            let maximized =
                compute_layout_rect(WindowLayoutAction::Maximize, dummy(), screen, &[screen]);
            assert_rect(maximized, screen);
        }
    }

    #[test]
    fn centers_preserves_size_and_almost_maximize_is_eighty_five_percent() {
        let screen = AxRect {
            x: 80.0,
            y: 24.0,
            width: 1840.0,
            height: 1056.0,
        };
        let current = AxRect {
            x: 10.0,
            y: 40.0,
            width: 400.0,
            height: 300.0,
        };
        assert_rect(
            compute_layout_rect(WindowLayoutAction::Center, current, screen, &[screen]),
            AxRect {
                x: 800.0,
                y: 402.0,
                width: 400.0,
                height: 300.0,
            },
        );
        let huge = AxRect {
            x: 0.0,
            y: 0.0,
            width: 4000.0,
            height: 3000.0,
        };
        let centered =
            compute_layout_rect(WindowLayoutAction::Center, huge, primary(), &[primary()]);
        assert_rect(
            centered,
            AxRect {
                x: -1040.0,
                y: -948.0,
                width: 4000.0,
                height: 3000.0,
            },
        );
        let almost = compute_layout_rect(
            WindowLayoutAction::AlmostMaximize,
            dummy(),
            screen,
            &[screen],
        );
        assert!((almost.width / screen.width - 0.85).abs() < 1e-12);
        assert!((almost.height / screen.height - 0.85).abs() < 1e-12);
        assert!((almost.x - (screen.x + (screen.width - almost.width) * 0.5)).abs() < 1e-9);
        assert!((almost.y - (screen.y + (screen.height - almost.height) * 0.5)).abs() < 1e-9);

        let left = left_screen();
        let almost_left =
            compute_layout_rect(WindowLayoutAction::AlmostMaximize, dummy(), left, &[left]);
        assert!((almost_left.width / left.width - 0.85).abs() < 1e-12);
        assert!(almost_left.x < 0.0);
    }

    #[test]
    fn next_display_scales_onto_screens_at_the_left_and_right() {
        let primary = primary();
        let right = right_screen();
        let left = left_screen();
        let centered = AxRect {
            x: 480.0,
            y: 288.0,
            width: 960.0,
            height: 528.0,
        };
        assert_rect(
            compute_layout_rect(
                WindowLayoutAction::NextDisplay,
                centered,
                primary,
                &[primary, right],
            ),
            AxRect {
                x: 2280.0,
                y: 405.0,
                width: 720.0,
                height: 450.0,
            },
        );
        assert_rect(
            compute_layout_rect(
                WindowLayoutAction::NextDisplay,
                centered,
                primary,
                &[primary, left],
            ),
            AxRect {
                x: -1080.0,
                y: 405.0,
                width: 720.0,
                height: 450.0,
            },
        );
        let on_right = AxRect {
            x: 2280.0,
            y: 405.0,
            width: 720.0,
            height: 450.0,
        };
        assert_rect(
            compute_layout_rect(
                WindowLayoutAction::NextDisplay,
                on_right,
                right,
                &[primary, right],
            ),
            centered,
        );

        let left_half = AxRect {
            x: -1440.0,
            y: 180.0,
            width: 720.0,
            height: 900.0,
        };
        assert_rect(
            compute_layout_rect(
                WindowLayoutAction::NextDisplay,
                left_half,
                left,
                &[left, right],
            ),
            AxRect {
                x: 1920.0,
                y: 180.0,
                width: 720.0,
                height: 900.0,
            },
        );
        let right_half = AxRect {
            x: 1920.0,
            y: 180.0,
            width: 720.0,
            height: 900.0,
        };
        assert_rect(
            compute_layout_rect(
                WindowLayoutAction::NextDisplay,
                right_half,
                right,
                &[left, right],
            ),
            left_half,
        );

        let overflow = AxRect {
            x: -50.0,
            y: 24.0,
            width: 3000.0,
            height: 500.0,
        };
        let clamped = compute_layout_rect(
            WindowLayoutAction::NextDisplay,
            overflow,
            primary,
            &[primary, right],
        );
        assert!(clamped.x >= right.x - 1e-6);
        assert!(clamped.y >= right.y - 1e-6);
        assert!(clamped.x + clamped.width <= right.x + right.width + 1e-6);
        assert!(clamped.y + clamped.height <= right.y + right.height + 1e-6);
        assert!((clamped.width - right.width).abs() < 1e-6);
        assert!((clamped.height - (500.0 / 1056.0 * 900.0)).abs() < 1e-6);

        let half = compute_layout_rect(WindowLayoutAction::LeftHalf, dummy(), primary, &[primary]);
        assert_rect(
            compute_layout_rect(WindowLayoutAction::NextDisplay, half, primary, &[primary]),
            half,
        );
        assert_rect(
            compute_layout_rect(
                WindowLayoutAction::Restore,
                centered,
                primary,
                &[primary, right],
            ),
            centered,
        );
        assert_eq!(
            screen_containing(left_half, &[primary, left, right]),
            Some(left)
        );
        assert_eq!(
            screen_containing(right_half, &[primary, left, right]),
            Some(right)
        );
    }

    #[test]
    fn restore_replays_the_frame_saved_before_the_first_snap() {
        let mut frames = HashMap::new();
        let original = AxRect {
            x: 120.0,
            y: 80.0,
            width: 640.0,
            height: 400.0,
        };
        let screen = primary();
        let left = compute_layout_rect(WindowLayoutAction::LeftHalf, original, screen, &[screen]);
        commit_layout_memory(
            &mut frames,
            &MemoryUpdate {
                pid: 42,
                action: WindowLayoutAction::LeftHalf,
                before: original,
                succeeded: true,
            },
        );
        commit_layout_memory(
            &mut frames,
            &MemoryUpdate {
                pid: 42,
                action: WindowLayoutAction::RightHalf,
                before: left,
                succeeded: true,
            },
        );
        assert_rect(frames[&42], original);
        commit_layout_memory(
            &mut frames,
            &MemoryUpdate {
                pid: 42,
                action: WindowLayoutAction::Maximize,
                before: AxRect {
                    x: 1.0,
                    y: 1.0,
                    width: 1.0,
                    height: 1.0,
                },
                succeeded: false,
            },
        );
        assert_rect(frames[&42], original);
        let other = AxRect {
            x: 4.0,
            y: 5.0,
            width: 6.0,
            height: 7.0,
        };
        commit_layout_memory(
            &mut frames,
            &MemoryUpdate {
                pid: 7,
                action: WindowLayoutAction::Center,
                before: other,
                succeeded: true,
            },
        );
        commit_layout_memory(
            &mut frames,
            &MemoryUpdate {
                pid: 42,
                action: WindowLayoutAction::Restore,
                before: left,
                succeeded: true,
            },
        );
        assert!(!frames.contains_key(&42));
        assert_rect(frames[&7], other);
        assert_ne!(left, original);
    }

    #[test]
    fn plugin_records_target_pid_and_previous_frames() {
        let plugin = WindowManagerPlugin::new();
        plugin.set_target_app(Some(0));
        plugin.set_target_app(Some(-4));
        plugin.set_target_app(None);
        assert!(util::lock(&plugin.target_pid).is_none());
        plugin.set_target_app(Some(42));
        assert_eq!(*util::lock(&plugin.target_pid), Some(42));
        let original = AxRect {
            x: 12.0,
            y: 8.0,
            width: 300.0,
            height: 200.0,
        };
        {
            let mut frames = util::lock(&plugin.previous_frames);
            commit_layout_memory(
                &mut frames,
                &MemoryUpdate {
                    pid: 42,
                    action: WindowLayoutAction::LeftHalf,
                    before: original,
                    succeeded: true,
                },
            );
        }
        assert_rect(util::lock(&plugin.previous_frames)[&42], original);
        assert_eq!(
            moved_toast(WindowLayoutAction::LeftHalf),
            "Moved window to Left Half"
        );
        assert_eq!(moved_toast(WindowLayoutAction::Restore), "Restored window");
        assert_eq!(
            moved_toast(WindowLayoutAction::NextDisplay),
            "Moved window to Next Display"
        );
    }

    #[test]
    fn chinese_and_english_queries_hit_layout_actions() {
        let cases = [
            ("左半屏", "window-manager:left-half"),
            ("右半屏", "window-manager:right-half"),
            ("上半屏", "window-manager:top-half"),
            ("下半屏", "window-manager:bottom-half"),
            ("左上", "window-manager:top-left"),
            ("右上", "window-manager:top-right"),
            ("左下", "window-manager:bottom-left"),
            ("右下", "window-manager:bottom-right"),
            ("最大化", "window-manager:maximize"),
            ("居中放大", "window-manager:almost-maximize"),
            ("居中", "window-manager:center"),
            ("left half", "window-manager:left-half"),
            ("right half", "window-manager:right-half"),
            ("next display", "window-manager:next-display"),
            ("restore window", "window-manager:restore"),
            ("almost maximize", "window-manager:almost-maximize"),
            ("Left-Half", "window-manager:left-half"),
        ];
        for (query, id) in cases {
            let items = search_layouts(query, false, 20);
            assert_eq!(
                items.first().map(|item| item.id.as_str()),
                Some(id),
                "{query}"
            );
            assert!(matches_layout_query(query), "{query}");
            let item = &items[0];
            assert_eq!(item.icon_key, "display");
            assert_eq!(item.kind, ItemKind::SystemCommand);
            match &item.primary_action {
                ItemAction::ExecutePlugin {
                    plugin_id,
                    action_id,
                    payload,
                } => {
                    assert_eq!(plugin_id, "window-manager");
                    assert!(id.ends_with(action_id.as_str()));
                    assert!(payload.is_empty());
                }
                other => panic!("unexpected action {other:?}"),
            }
        }
        assert!(!matches_layout_query("bluetooth"));
        assert!(!matches_layout_query("   "));
        assert!(search_layouts("", false, 20).is_empty());
        let all = search_layouts("", true, 50);
        assert_eq!(
            all.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
            vec![
                "window-manager:left-half",
                "window-manager:right-half",
                "window-manager:top-half",
                "window-manager:bottom-half",
                "window-manager:top-left",
                "window-manager:top-right",
                "window-manager:bottom-left",
                "window-manager:bottom-right",
                "window-manager:maximize",
                "window-manager:almost-maximize",
                "window-manager:center",
                "window-manager:next-display",
                "window-manager:restore",
            ]
        );
        assert_eq!(search_layouts("", true, 3).len(), 3);
    }

    #[test]
    fn trigger_acceptance_ignores_other_plugins() {
        let foreign = ctx(Some("sys"), "left half", "sys left half");
        assert!(accepted_query(&foreign).is_none());
        let triggered_ctx = ctx(Some("WM"), "  右半屏 ", "WM 右半屏");
        let (text, triggered) = accepted_query(&triggered_ctx).unwrap();
        assert!(triggered);
        assert_eq!(text, "右半屏");
        let global = ctx(None, "", "  左半屏 ");
        let (text, triggered) = accepted_query(&global).unwrap();
        assert!(!triggered);
        assert_eq!(text, "左半屏");
        let empty = ctx(None, "   ", "   ");
        assert!(accepted_query(&empty).is_none());
        let guided = with_accessibility_guide(search_layouts("最大化", false, 10), true);
        assert_eq!(guided[0].id, "window-manager:accessibility");
        match &guided[0].primary_action {
            ItemAction::OpenUrl { url } => assert_eq!(url, ACCESSIBILITY_URL),
            other => panic!("{other:?}"),
        }
        assert!(guided[0].subtitle.contains("Privacy & Security"));
        assert!(with_accessibility_guide(Vec::new(), true).is_empty());
        assert_ne!(
            with_accessibility_guide(search_layouts("center", false, 5), false)[0].id,
            "window-manager:accessibility"
        );
    }

    #[tokio::test]
    async fn execute_rejects_unknown_actions_and_missing_targets() {
        let plugin = WindowManagerPlugin::new();
        let cancel = CancellationToken::new();
        assert!(plugin.run_execute("nope", "", &cancel).await.is_err());
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(
            plugin
                .run_query(&ctx(Some("wm"), "", "wm"), &cancelled)
                .await
                .is_empty()
        );
        assert!(
            plugin
                .run_execute("left-half", "", &cancelled)
                .await
                .is_err()
        );

        let outcome = plugin
            .run_execute("layout", "center", &cancel)
            .await
            .unwrap();
        #[cfg(target_os = "macos")]
        {
            assert!(!outcome.close_launcher);
            assert_eq!(
                outcome.toast.as_deref(),
                Some("No target application. Focus a window, then open Spark.")
            );
        }
        #[cfg(not(target_os = "macos"))]
        {
            assert!(!outcome.close_launcher);
            assert_eq!(
                outcome.toast.as_deref(),
                Some("Window management is only supported on macOS")
            );
        }
    }
}
