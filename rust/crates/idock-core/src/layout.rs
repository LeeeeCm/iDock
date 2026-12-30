use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

use crate::preferences::MenuHiding;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(C)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(self) -> i32 {
        self.right - self.left
    }

    pub const fn height(self) -> i32 {
        self.bottom - self.top
    }

    pub const fn covers(self, other: PixelRect) -> bool {
        self.left <= other.left
            && self.top <= other.top
            && self.right >= other.right
            && self.bottom >= other.bottom
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Values match `ABE_LEFT` / `ABE_TOP` / `ABE_RIGHT` / `ABE_BOTTOM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum DockEdge {
    Left = 0,
    Top = 1,
    Right = 2,
    #[default]
    Bottom = 3,
}

impl DockEdge {
    pub const fn is_side(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }

    pub const fn direction(self) -> (i32, i32) {
        match self {
            Self::Left => (-1, 0),
            Self::Top => (0, -1),
            Self::Right => (1, 0),
            Self::Bottom => (0, 1),
        }
    }

    pub const fn near(self, monitor: PixelRect, x: i32, y: i32, band: i32) -> bool {
        if x < monitor.left || x >= monitor.right || y < monitor.top || y >= monitor.bottom {
            return false;
        }
        match self {
            Self::Left => x - monitor.left < band,
            Self::Right => monitor.right - x <= band,
            Self::Top => y - monitor.top < band,
            Self::Bottom => monitor.bottom - y <= band,
        }
    }

    pub fn place(self, area: PixelRect, outer: i32, w: i32, h: i32, scale: f64) -> (i32, i32) {
        let gap = (3.0 * scale).round() as i32;
        let x = area.left + (area.width() - w).max(0) / 2;
        let y = area.top + (area.height() - h).max(0) / 2;
        match self {
            Self::Left => (outer + gap, y),
            Self::Right => (outer - w - gap, y),
            Self::Top => (x, outer + gap),
            Self::Bottom => (x, outer - h - gap),
        }
    }

    pub const fn boundary(self, area: PixelRect) -> i32 {
        match self {
            Self::Top => area.top,
            Self::Left => area.left,
            Self::Right => area.right,
            Self::Bottom => area.bottom,
        }
    }
}

pub const fn hide_menu(mode: MenuHiding, fullscreen: bool) -> bool {
    match mode {
        MenuHiding::Always => true,
        MenuHiding::Never => false,
        MenuHiding::Desktop => !fullscreen,
        MenuHiding::FullScreen => fullscreen,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayGeom {
    pub bounds: PixelRect,
    pub work: PixelRect,
    pub primary: bool,
    pub scale: f64,
}

impl DisplayGeom {
    pub fn px(&self, dip: f64) -> i32 {
        (dip * self.scale).round() as i32
    }

    pub fn menu_height(&self) -> i32 {
        self.px(31.0)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Foreground {
    pub handle: isize,
    pub rect: PixelRect,
    pub maximized: bool,
    pub own: bool,
    pub transient: bool,
}

pub fn covers_display(active: Foreground, screen: &DisplayGeom, include_maximized: bool) -> bool {
    let box_rect = active.rect;
    if active.handle == 0 || box_rect.width() <= 0 || box_rect.height() <= 0 {
        return false;
    }
    if box_rect.covers(screen.bounds) && !active.maximized {
        return true;
    }
    if !include_maximized {
        return false;
    }
    let area = screen.work;
    if active.maximized {
        let cx = box_rect.left + box_rect.width() / 2;
        let cy = box_rect.top + box_rect.height() / 2;
        return screen.bounds.contains(cx, cy);
    }
    box_rect.covers(PixelRect::new(
        area.left + 1,
        area.top + 1,
        area.right - 1,
        area.bottom - 1,
    ))
}

/// Edge reveal state machine matching `EdgeIntent.cs`.
#[derive(Debug, Clone, Copy, Default)]
pub struct EdgeIntent {
    last_x: i32,
    last_y: i32,
    sampled: bool,
    pressed_here: bool,
    settled_since: Option<i64>,
}

impl EdgeIntent {
    #[allow(clippy::too_many_arguments)]
    pub fn reveal(
        &mut self,
        edge: DockEdge,
        screen: &DisplayGeom,
        area: PixelRect,
        displays: &[DisplayGeom],
        x: i32,
        y: i32,
        now_ms: i64,
        maximized: bool,
        pressed: bool,
        exposed: bool,
    ) -> bool {
        let band = screen.px(6.0);
        let physical = edge.near(screen.bounds, x, y, band);
        let near = physical || edge.near(area, x, y, band);
        let dx = if self.sampled { (x - self.last_x).abs() } else { 0 };
        let dy = if self.sampled { (y - self.last_y).abs() } else { 0 };
        self.last_x = x;
        self.last_y = y;
        self.sampled = true;

        if !near || exposed {
            self.pressed_here = false;
            self.settled_since = None;
            return near;
        }

        let seam = physical && shared_edge(edge, screen.bounds, displays, x, y);
        if !seam && !maximized {
            return true;
        }
        if pressed {
            self.pressed_here = true;
        }
        if self.pressed_here {
            return false;
        }

        let bounds = if physical { screen.bounds } else { area };
        let (across, along) = if edge.is_side() { (dx, dy) } else { (dy, dx) };
        let sliding = across < band && along > screen.px(2.0) && along > across;
        let exact = edge.near(bounds, x, y, 1);
        if !seam && exact && !sliding && (across > 0 || self.settled_since.is_none()) {
            return true;
        }

        if !seam && !edge.near(bounds, x, y, screen.px(3.0)) {
            self.settled_since = None;
            return false;
        }
        if self.settled_since.is_none() || across > 0 || along > screen.px(1.0) {
            self.settled_since = Some(now_ms);
        }
        now_ms - self.settled_since.unwrap_or(now_ms) >= 40
    }
}

fn shared_edge(
    edge: DockEdge,
    bounds: PixelRect,
    displays: &[DisplayGeom],
    mut x: i32,
    mut y: i32,
) -> bool {
    match edge {
        DockEdge::Left => x = bounds.left - 1,
        DockEdge::Right => x = bounds.right,
        DockEdge::Top => y = bounds.top - 1,
        DockEdge::Bottom => y = bounds.bottom,
    }
    displays.iter().any(|d| d.bounds.contains(x, y))
}

/// Bottom placement helper matching `DockPlacement.Bottom`.
pub fn dock_bottom_origin(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    width: i32,
    height: i32,
    scale: f64,
) -> (i32, i32) {
    (
        left + (right - left - width).max(0) / 2,
        top.max(bottom - height - (3.0 * scale).round() as i32),
    )
}

/// Overflow slot calculation matching `DockWindow.VisibleCount`.
pub fn visible_dock_count(total: usize, length: f64, size: f64, gap: f64, options: usize) -> usize {
    if !length.is_finite() {
        return total;
    }
    let chrome = 74.0 + size * 3.0 + gap * 0.6 + (options as f64) * (size + gap * 0.5);
    let usable = length - 34.0 - (size * 0.8).max(24.0) - chrome;
    let slots = (usable / (size + gap)).floor().max(0.0) as usize;
    if total <= slots {
        total
    } else {
        slots.saturating_sub(1)
    }
}

/// Drag-grip icon size calculation matching `DockWindow.GripSize`.
pub fn grip_icon_size(initial: f64, dx: f64, dy: f64, edge: DockEdge, scale: f64) -> f64 {
    let (dir_x, dir_y) = edge.direction();
    let raw = initial - (dx * dir_x as f64 + dy * dir_y as f64) / scale.max(0.5);
    ((raw / 2.0).round() * 2.0).clamp(24.0, 96.0)
}

/// Activity badge & progress parser matching `DockActivity.cs`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Activity {
    pub unread: u32,
    pub percent: Option<u8>,
}

impl Activity {
    pub fn add(self, text: &str) -> Self {
        static COUNT_RE: OnceLock<Regex> = OnceLock::new();
        static PROGRESS_RE: OnceLock<Regex> = OnceLock::new();
        static TASK_RE: OnceLock<Regex> = OnceLock::new();

        let count_re = COUNT_RE.get_or_init(|| {
            Regex::new(r"(?i)^(?:[\(（【\[](\d{1,5})\+?[\)）】\]]|(\d{1,5})\s*(?:条未读|封未读|unread\b))").unwrap()
        });
        let progress_re = PROGRESS_RE.get_or_init(|| {
            Regex::new(r"(?:^|[^\d.])(\d{1,3})(?:\.\d+)?\s*[%％]").unwrap()
        });
        let task_re = TASK_RE.get_or_init(|| {
            Regex::new(r"(?i)下载|传输|复制|安装|更新中|导出|上传|进度|渲染|完成|complete|download|upload|installing|copying|rendering|exporting|transferring").unwrap()
        });

        let trimmed = text.trim_start();
        let mut unread = self.unread;
        if let Some(caps) = count_re.captures(trimmed)
            && let Some(m) = caps.get(1).or_else(|| caps.get(2))
            && let Ok(n) = m.as_str().parse::<u32>()
        {
            unread = unread.max(n);
        }

        let mut percent = self.percent;
        if task_re.is_match(trimmed)
            && let Some(caps) = progress_re.captures(trimmed)
            && let Some(m) = caps.get(1)
            && let Ok(v) = m.as_str().parse::<u8>()
            && v < 100
        {
            percent = Some(percent.map_or(v, |prev| prev.min(v)));
        }

        Self { unread, percent }
    }

    pub fn format_status(self) -> String {
        let mut parts = Vec::new();
        if self.unread > 0 {
            parts.push(format!("{} 条未读", self.unread));
        }
        if let Some(p) = self.percent {
            parts.push(format!("进度 {}%", p));
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GalleryMode {
    Preview,
    Switch,
    Overview,
    Stage,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GalleryMetrics {
    pub columns: usize,
    pub rows: usize,
    pub cell_width: f64,
    pub cell_height: f64,
}

/// Grid sizing matching `WindowGallery.xaml.cs`.
pub fn gallery_metrics(mode: GalleryMode, count: usize, work_w_dip: f64, work_h_dip: f64) -> GalleryMetrics {
    let w = (work_w_dip - 54.0).max(120.0);
    let h = (work_h_dip - if mode == GalleryMode::Switch { 216.0 } else { 126.0 }).max(100.0);
    let n = count.max(1);
    match mode {
        GalleryMode::Stage => {
            let rows = ((h / 125.0).floor() as usize).clamp(1, 6);
            let cell_width = w.min(166.0);
            let cell_height = (h / n.clamp(1, rows) as f64).min(134.0);
            GalleryMetrics {
                columns: 1,
                rows,
                cell_width,
                cell_height,
            }
        }
        GalleryMode::Overview => {
            let max_cols = ((w / 214.0).floor() as usize).max(1).min(6);
            let est = (((n as f64) * w / h * 0.65).sqrt().ceil() as usize).min(n);
            let columns = est.clamp(1, max_cols);
            let rows = ((h / 170.0).floor() as usize).clamp(1, 6);
            let cell_width = (w / columns as f64).min(510.0);
            let used_rows = n.div_ceil(columns).clamp(1, rows);
            let cell_height = (cell_width * 0.55 + 50.0).min(h / used_rows as f64);
            GalleryMetrics {
                columns,
                rows,
                cell_width,
                cell_height,
            }
        }
        GalleryMode::Preview | GalleryMode::Switch => {
            let max_cols = ((w / 210.0).floor() as usize).max(1).min(5);
            let columns = n.clamp(1, max_cols);
            let cell_width = (w / columns as f64).min(248.0);
            let cell_height = (cell_width * 0.55 + 50.0).min(h);
            GalleryMetrics {
                columns,
                rows: 1,
                cell_width,
                cell_height,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_intent_blocks_scrollbar_drag_and_requires_dwell_on_seam() {
        let primary = DisplayGeom {
            bounds: PixelRect::new(0, 0, 1920, 1080),
            work: PixelRect::new(0, 31, 1920, 1080),
            primary: true,
            scale: 1.0,
        };
        let right = DisplayGeom {
            bounds: PixelRect::new(1920, 0, 3840, 1080),
            work: PixelRect::new(1920, 31, 3840, 1080),
            primary: false,
            scale: 1.0,
        };
        let displays = [primary, right];

        // Scrollbar drag on maximized bottom edge must stay suppressed even after release.
        let mut intent = EdgeIntent::default();
        assert!(!intent.reveal(DockEdge::Bottom, &primary, primary.work, &displays, 500, 1079, 100, true, true, false));
        assert!(!intent.reveal(DockEdge::Bottom, &primary, primary.work, &displays, 500, 1079, 200, true, false, false));
        // Leave band then push back to 1px exact edge -> reveals immediately.
        assert!(!intent.reveal(DockEdge::Bottom, &primary, primary.work, &displays, 500, 1000, 250, true, false, false));
        assert!(intent.reveal(DockEdge::Bottom, &primary, primary.work, &displays, 500, 1079, 270, true, false, false));

        // Shared right seam requires 40ms dwell.
        let mut seam_intent = EdgeIntent::default();
        assert!(!seam_intent.reveal(DockEdge::Right, &primary, primary.work, &displays, 1919, 500, 1000, false, false, false));
        assert!(!seam_intent.reveal(DockEdge::Right, &primary, primary.work, &displays, 1919, 500, 1030, false, false, false));
        assert!(seam_intent.reveal(DockEdge::Right, &primary, primary.work, &displays, 1919, 500, 1040, false, false, false));
    }

    #[test]
    fn activity_parses_unread_and_progress() {
        let a = Activity::default()
            .add("(12) 微信")
            .add("正在下载更新 45.8%");
        assert_eq!(a.unread, 12);
        assert_eq!(a.percent, Some(45));
        assert_eq!(a.format_status(), "12 条未读 · 进度 45%");

        // Percentage without a task word is ignored.
        let b = Activity::default().add("100% 音量");
        assert_eq!(b.percent, None);
    }

    #[test]
    fn overflow_visible_count_respects_chrome_and_overflow_slot() {
        // Plenty of room -> all items visible
        assert_eq!(visible_dock_count(8, 1920.0, 48.0, 10.0, 0), 8);
        // Tight room -> reserves 1 slot for overflow icon
        let v = visible_dock_count(30, 800.0, 48.0, 10.0, 1);
        assert!(v < 30 && v > 0);
    }
}
