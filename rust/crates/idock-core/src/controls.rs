use std::collections::HashMap;
use std::path::Path;

pub const UNPIN_DISTANCE_DIPS: f64 = 48.0;
pub const UNPIN_DWELL_MS: i64 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockItemKind {
    Application,
    File,
    Folder,
    Stack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockKeyAction {
    FocusPrevious,
    FocusNext,
    ReorderBackward,
    ReorderForward,
    Unpin,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockDragUpdate {
    pub target_index: usize,
    pub is_outside: bool,
    pub unpin_armed: bool,
    pub unpin_cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockDragCompletion {
    pub item_id: String,
    pub start_index: usize,
    pub target_index: usize,
    pub requests_reorder: bool,
    pub requests_unpin: bool,
}

/// Drag-reorder and pull-off-to-unpin state machine matching `DockDragTracker.cs`.
#[derive(Debug, Default)]
pub struct DockDragTracker {
    slot_centers: Vec<f64>,
    item_id: String,
    start_index: usize,
    target_index: usize,
    active: bool,
    unpin_armed: bool,
    ever_armed: bool,
    unpin_cancelled: bool,
    outside_since_ms: Option<i64>,
}

impl DockDragTracker {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn item_id(&self) -> &str {
        &self.item_id
    }

    pub fn start_index(&self) -> usize {
        self.start_index
    }

    pub fn target_index(&self) -> usize {
        self.target_index
    }

    pub fn is_unpin_armed(&self) -> bool {
        self.unpin_armed
    }

    pub fn is_outside(&self) -> bool {
        self.outside_since_ms.is_some()
    }

    pub fn begin_item_drag(&mut self, id: impl Into<String>, source_index: usize, item_centers: &[f64]) -> bool {
        let id = id.into();
        if id.trim().is_empty() || source_index >= item_centers.len() {
            return false;
        }
        self.item_id = id;
        self.start_index = source_index;
        self.target_index = source_index;
        self.slot_centers.clear();
        for (i, &c) in item_centers.iter().enumerate() {
            if i != source_index {
                self.slot_centers.push(c);
            }
        }
        self.active = true;
        self.unpin_armed = false;
        self.ever_armed = false;
        self.unpin_cancelled = false;
        self.outside_since_ms = None;
        true
    }

    pub fn update(&mut self, pointer_x: f64, outside_distance: f64, now_ms: i64) -> Option<DockDragUpdate> {
        if !self.active {
            return None;
        }
        self.target_index = self.slot_centers.iter().filter(|&&c| c < pointer_x).count();
        let outside = outside_distance > UNPIN_DISTANCE_DIPS;
        if outside {
            let since = *self.outside_since_ms.get_or_insert(now_ms);
            self.unpin_armed = now_ms - since > UNPIN_DWELL_MS;
            if self.unpin_armed {
                self.ever_armed = true;
            }
            self.unpin_cancelled = false;
        } else {
            self.outside_since_ms = None;
            self.unpin_armed = false;
            if self.ever_armed {
                self.unpin_cancelled = true;
            }
        }
        Some(DockDragUpdate {
            target_index: self.target_index,
            is_outside: outside,
            unpin_armed: self.unpin_armed,
            unpin_cancelled: self.unpin_cancelled,
        })
    }

    pub fn complete(&mut self) -> Option<DockDragCompletion> {
        if !self.active {
            return None;
        }
        let unpin = self.unpin_armed;
        let result = DockDragCompletion {
            item_id: std::mem::take(&mut self.item_id),
            start_index: self.start_index,
            target_index: self.target_index,
            requests_reorder: !unpin && self.target_index != self.start_index,
            requests_unpin: unpin,
        };
        self.reset();
        Some(result)
    }

    pub fn cancel(&mut self) {
        self.reset();
    }

    fn reset(&mut self) {
        self.active = false;
        self.unpin_armed = false;
        self.ever_armed = false;
        self.unpin_cancelled = false;
        self.outside_since_ms = None;
        self.slot_centers.clear();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DockDropIntents {
    pub pin_paths: Vec<String>,
    pub stack_folder_paths: Vec<String>,
    pub insertion_index: usize,
}

pub fn classify_drop_paths(paths: &[String], insertion_index: usize) -> DockDropIntents {
    let mut pin_paths = Vec::new();
    let mut stack_folder_paths = Vec::new();
    for p in paths {
        if p.trim().is_empty() {
            continue;
        }
        if Path::new(p).is_dir() {
            stack_folder_paths.push(p.clone());
        } else {
            pin_paths.push(p.clone());
        }
    }
    DockDropIntents {
        pin_paths,
        stack_folder_paths,
        insertion_index,
    }
}

/// Stable window identity matching `WindowRef(Handle, Pid, Born, ...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowId {
    pub handle: isize,
    pub pid: u32,
    pub born: i64,
    pub monitor: isize,
    pub app_id: String,
    pub title: String,
    pub minimized: bool,
    pub active: bool,
}

impl WindowId {
    pub fn same_identity(&self, other: &Self) -> bool {
        self.handle != 0
            && self.handle == other.handle
            && self.pid == other.pid
            && self.born == other.born
    }
}

/// MRU focus history matching `WindowHistory.cs`.
#[derive(Debug, Default)]
pub struct WindowHistory {
    ordered: Vec<WindowId>,
}

impl WindowHistory {
    pub fn observe(&mut self, current_foreground: isize, live: &[WindowId], z_order: &[isize]) {
        let by_handle: HashMap<isize, &WindowId> = live.iter().map(|w| (w.handle, w)).collect();
        let mut next = Vec::with_capacity(live.len());
        let mut used = std::collections::HashSet::with_capacity(live.len());

        if let Some(&fg) = by_handle.get(&current_foreground) {
            next.push(fg.clone());
            used.insert(fg.handle);
        }
        for old in &self.ordered {
            if let Some(&cur) = by_handle.get(&old.handle)
                && old.same_identity(cur)
                && used.insert(cur.handle)
            {
                next.push(cur.clone());
            }
        }
        for &h in z_order {
            if let Some(&cur) = by_handle.get(&h)
                && used.insert(cur.handle)
            {
                next.push(cur.clone());
            }
        }
        for cur in live {
            if used.insert(cur.handle) {
                next.push(cur.clone());
            }
        }
        self.ordered = next;
    }

    pub fn touch(&mut self, handle: isize) {
        if let Some(pos) = self.ordered.iter().position(|w| w.handle == handle) {
            let item = self.ordered.remove(pos);
            self.ordered.insert(0, item);
        }
    }

    pub fn items(&self) -> &[WindowId] {
        &self.ordered
    }

    pub fn groups(&self, monitor: Option<isize>) -> Vec<Vec<WindowId>> {
        let mut groups: Vec<(String, Vec<WindowId>)> = Vec::new();
        for w in &self.ordered {
            if let Some(m) = monitor
                && w.monitor != m
            {
                continue;
            }
            if let Some((_, list)) = groups
                .iter_mut()
                .find(|(id, _)| id.eq_ignore_ascii_case(&w.app_id))
            {
                list.push(w.clone());
            } else {
                groups.push((w.app_id.clone(), vec![w.clone()]));
            }
        }
        groups.into_iter().map(|(_, v)| v).collect()
    }
}

/// Alt+Tab cycle cursor matching `AppCycle`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AppCycle {
    pub app_index: usize,
    pub window_index: usize,
}

impl AppCycle {
    pub fn step(&mut self, group_sizes: &[usize], delta: isize) {
        if group_sizes.is_empty() {
            self.app_index = 0;
            self.window_index = 0;
            return;
        }
        if group_sizes.len() == 1 {
            let len = group_sizes[0].max(1) as isize;
            self.app_index = 0;
            self.window_index = (self.window_index as isize + delta).rem_euclid(len) as usize;
        } else {
            let len = group_sizes.len() as isize;
            self.app_index = (self.app_index as isize + delta).rem_euclid(len) as usize;
            self.window_index = 0;
        }
    }

    pub fn step_window(&mut self, group_sizes: &[usize], delta: isize) {
        let Some(&size) = group_sizes.get(self.app_index) else {
            return;
        };
        if size == 0 {
            return;
        }
        self.window_index = (self.window_index as isize + delta).rem_euclid(size as isize) as usize;
    }
}

/// Launch anti-double-click guard matching `WindowRouter.cs` (5000ms lock after launch).
#[derive(Debug, Default)]
pub struct LaunchThrottle {
    locks: HashMap<String, i64>,
}

impl LaunchThrottle {
    pub const LOCK_MS: i64 = 5000;

    pub fn begin(&mut self, key: &str, now_ms: i64) -> bool {
        let k = key.to_ascii_lowercase();
        if let Some(&until) = self.locks.get(&k)
            && now_ms < until
        {
            return false;
        }
        self.locks.insert(k, i64::MAX);
        true
    }

    pub fn finish(&mut self, key: &str, now_ms: i64, started: bool) {
        let k = key.to_ascii_lowercase();
        if started {
            self.locks.insert(k, now_ms.saturating_add(Self::LOCK_MS));
        } else {
            self.locks.remove(&k);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_tracker_reorders_and_arms_unpin_after_200ms() {
        let mut t = DockDragTracker::default();
        assert!(t.begin_item_drag("a", 0, &[10.0, 60.0, 110.0]));
        let u1 = t.update(80.0, 10.0, 100).unwrap();
        assert_eq!(u1.target_index, 1);
        assert!(!u1.unpin_armed);

        // Pull outside (>48 DIP) for 150ms -> not yet armed
        let u2 = t.update(80.0, 60.0, 200).unwrap();
        assert!(u2.is_outside && !u2.unpin_armed);
        let u3 = t.update(80.0, 60.0, 350).unwrap();
        assert!(!u3.unpin_armed);
        // Past 200ms -> armed
        let u4 = t.update(80.0, 60.0, 401).unwrap();
        assert!(u4.unpin_armed);
        // Drag back inside -> cancelled
        let u5 = t.update(120.0, 5.0, 450).unwrap();
        assert!(!u5.unpin_armed && u5.unpin_cancelled);

        let done = t.complete().unwrap();
        assert!(done.requests_reorder && !done.requests_unpin);
        assert_eq!(done.target_index, 2);
    }

    #[test]
    fn app_cycle_steps_windows_when_single_group_else_apps() {
        let mut c = AppCycle::default();
        c.step(&[3], 1);
        assert_eq!((c.app_index, c.window_index), (0, 1));
        c.step(&[2, 3, 1], -1);
        assert_eq!((c.app_index, c.window_index), (2, 0));
    }
}
