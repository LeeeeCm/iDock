use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Produces a deterministic 32-lowercase-hex GUID-N identifier for a pinned local file/folder path
/// (matching C# `Guid.NewGuid().ToString("N")` format accepted by `validate_pin`).
pub fn pin_guid_for_path(path: &str) -> String {
    let upper = path.to_uppercase();
    let digest = Sha256::digest(upper.as_bytes());
    let mut out = String::with_capacity(32);
    for b in &digest[..16] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

use crate::layout::DockEdge;

pub const HOVER_RATE_DEFAULT: f64 = 72.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Finish {
    #[default]
    Liquid,
    Frost,
    Black,
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum PanelTone {
    #[default]
    System,
    Mist,
    Graphite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum MenuHiding {
    #[default]
    FullScreen,
    Always,
    Desktop,
    Never,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SavedPin {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub folder: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_app: Option<String>,
    #[serde(default)]
    pub separate: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_id: Option<String>,
}

fn default_version() -> i32 {
    1
}
fn default_true() -> bool {
    true
}
fn default_icon_size() -> f64 {
    48.0
}
fn default_roundness() -> f64 {
    58.0
}
fn default_refraction() -> f64 {
    78.0
}
fn default_spacing() -> f64 {
    10.0
}
fn default_zoom() -> f64 {
    32.0
}
fn default_response() -> f64 {
    HOVER_RATE_DEFAULT
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IslandStyle {
    Off,
    #[default]
    Notch,
    Capsule,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct DesktopPreferences {
    #[serde(default)]
    pub island: IslandStyle,
    #[serde(default = "default_version")]
    pub version: i32,
    #[serde(default)]
    pub finish: Finish,
    #[serde(default)]
    pub tone: PanelTone,
    #[serde(default)]
    pub edge: DockEdge,
    #[serde(default = "default_true")]
    pub top_bar: bool,
    #[serde(default)]
    pub status_on_left: bool,
    #[serde(default = "default_true")]
    pub dock_clock: bool,
    #[serde(default)]
    pub menu_hide: MenuHiding,
    #[serde(default)]
    pub auto_hide_dock: bool,
    #[serde(default)]
    pub hide_menu_on_maximize: bool,
    #[serde(default)]
    pub allow_in_fullscreen: bool,
    #[serde(default = "default_true")]
    pub window_previews: bool,
    #[serde(default)]
    pub app_switcher: bool,
    #[serde(default)]
    pub window_overview: bool,
    #[serde(default)]
    pub stage_manager: bool,
    #[serde(default)]
    pub windows_click: bool,
    #[serde(default = "default_true")]
    pub indicators: bool,
    #[serde(default = "default_true")]
    pub recent_apps: bool,
    #[serde(default = "default_true")]
    pub magnify: bool,
    #[serde(default)]
    pub low_memory: bool,
    #[serde(default = "default_icon_size")]
    pub icon_size: f64,
    #[serde(default = "default_roundness")]
    pub roundness: f64,
    #[serde(default = "default_refraction")]
    pub refraction: f64,
    #[serde(default = "default_spacing")]
    pub spacing: f64,
    #[serde(default = "default_zoom")]
    pub zoom: f64,
    #[serde(default = "default_response")]
    pub response: f64,
    #[serde(default)]
    pub search: bool,
    #[serde(default)]
    pub task_view: bool,
    #[serde(default)]
    pub recycle_bin: bool,
    #[serde(default)]
    pub pins: Option<Vec<SavedPin>>,
    #[serde(default)]
    pub known_windows_pins: Option<Vec<String>>,
}

impl Default for DesktopPreferences {
    fn default() -> Self {
        Self {
            version: 1,
            finish: Finish::Liquid,
            tone: PanelTone::System,
            edge: DockEdge::Bottom,
            top_bar: true,
            status_on_left: false,
            dock_clock: true,
            menu_hide: MenuHiding::FullScreen,
            auto_hide_dock: false,
            hide_menu_on_maximize: false,
            allow_in_fullscreen: false,
            island: IslandStyle::default(),
            window_previews: true,
            app_switcher: false,
            window_overview: false,
            stage_manager: false,
            windows_click: false,
            indicators: true,
            recent_apps: true,
            magnify: true,
            low_memory: false,
            icon_size: 48.0,
            roundness: 58.0,
            refraction: 78.0,
            spacing: 10.0,
            zoom: 32.0,
            response: HOVER_RATE_DEFAULT,
            search: false,
            task_view: false,
            recycle_bin: false,
            pins: None,
            known_windows_pins: None,
        }
    }
}

impl DesktopPreferences {
    pub fn clamped(mut self) -> Self {
        self.icon_size = clamp_finite(self.icon_size, 24.0, 96.0, 48.0);
        self.roundness = clamp_finite(self.roundness, 0.0, 100.0, 58.0);
        self.refraction = clamp_finite(self.refraction, 0.0, 100.0, 78.0);
        self.spacing = clamp_finite(self.spacing, 6.0, 24.0, 10.0);
        self.zoom = clamp_finite(self.zoom, 10.0, 100.0, 32.0);
        self.response = clamp_finite(self.response, 38.0, 100.0, HOVER_RATE_DEFAULT);
        self
    }

    pub fn is_light_panel(&self, system_light: bool) -> bool {
        if self.finish != Finish::Clear {
            return self.finish == Finish::Frost;
        }
        match self.tone {
            PanelTone::System => system_light,
            PanelTone::Mist => true,
            PanelTone::Graphite => false,
        }
    }
}

fn clamp_finite(v: f64, lo: f64, hi: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        fallback
    }
}

/// Checks whether a string is a 32-character lowercase/uppercase hex GUID ("N" format).
pub fn is_guid_n(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Checks whether a path is a fully-qualified Windows path (e.g. `C:\...` or `\\server\share\...`).
pub fn is_fully_qualified_windows_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
    {
        return true;
    }
    if bytes.len() >= 5 && (s.starts_with("\\\\") || s.starts_with("//")) {
        return true;
    }
    false
}

/// Matches C# `LauncherLinks.LocalExecutable`: fully-qualified local drive `.exe` path (no UNC).
pub fn is_local_executable_path(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 7 {
        return false;
    }
    let has_drive = bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/');
    if !has_drive {
        return false;
    }
    if s.len() < 4 {
        return false;
    }
    s[s.len() - 4..].eq_ignore_ascii_case(".exe")
}

fn validate_pin(pin: &SavedPin) -> bool {
    if pin.id.is_empty() {
        return false;
    }
    if let Some(ref linked) = pin.linked_app
        && !is_local_executable_path(linked)
    {
        return false;
    }
    match &pin.path {
        None => {
            matches!(pin.id.as_str(), "Files" | "Notes" | "Calculator")
                || (pin.id.starts_with("Win-") && is_guid_n(&pin.id[4..]))
        }
        Some(path) => is_guid_n(&pin.id) && is_fully_qualified_windows_path(path),
    }
}

pub struct PreferencesStore {
    path: PathBuf,
    read_only: bool,
}

impl PreferencesStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            read_only: false,
        }
    }

    pub fn user() -> Self {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self::new(base.join("iDock").join("desktop-v1.json"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn load(&mut self) -> DesktopPreferences {
        if !self.path.exists() {
            return DesktopPreferences::default();
        }
        let Ok(text) = fs::read_to_string(&self.path) else {
            self.read_only = true;
            return DesktopPreferences::default();
        };
        let Ok(mut parsed) = serde_json::from_str::<DesktopPreferences>(&text) else {
            self.read_only = true;
            return DesktopPreferences::default();
        };
        if parsed.version != 1 {
            self.read_only = true;
            return DesktopPreferences::default();
        }
        if let Some(ref mut pins) = parsed.pins {
            let mut seen = HashSet::with_capacity(pins.len());
            for pin in pins.iter_mut() {
                // Self-heal legacy path-as-ID pins into canonical 32-hex GUID-N IDs.
                if let Some(ref path) = pin.path
                    && !is_guid_n(&pin.id)
                    && pin.id.eq_ignore_ascii_case(path)
                    && is_fully_qualified_windows_path(path)
                {
                    pin.id = pin_guid_for_path(path);
                }
                if !validate_pin(pin) || !seen.insert(pin.id.clone()) {
                    self.read_only = true;
                    return DesktopPreferences::default();
                }
            }
        }
        parsed.clamped()
    }

    pub fn save(&self, value: &DesktopPreferences) -> bool {
        if self.read_only {
            return false;
        }
        let Some(parent) = self.path.parent() else {
            return false;
        };
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
        let Ok(json) = serde_json::to_string_pretty(value) else {
            return false;
        };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp = PathBuf::from(format!(
            "{}.{}.{}.tmp",
            self.path.display(),
            std::process::id(),
            stamp
        ));
        if fs::write(&temp, json).is_err() {
            let _ = fs::remove_file(&temp);
            return false;
        }
        // On Windows, `fs::rename` replaces existing files in modern std, or fallback if needed.
        if fs::rename(&temp, &self.path).is_err() {
            let _ = fs::remove_file(&self.path);
            if fs::rename(&temp, &self.path).is_err() {
                let _ = fs::remove_file(&temp);
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn island_legacy_and_roundtrip() {
        let mut v = serde_json::to_value(super::DesktopPreferences::default()).unwrap();
        v.as_object_mut().unwrap().remove("Island");
        let mut prefs: super::DesktopPreferences = serde_json::from_value(v).unwrap();
        assert_eq!(prefs.island, super::IslandStyle::Notch);
        for style in [super::IslandStyle::Capsule, super::IslandStyle::Off] {
            prefs.island = style;
            let copy: super::DesktopPreferences = serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
            assert_eq!(copy.island, style);
        }
    }

    use super::*;

    #[test]
    fn parses_csharp_desktop_v1_json_and_clamps() {
        let json = r#"{
            "Version": 1,
            "Finish": "Frost",
            "Tone": "Graphite",
            "Edge": "Left",
            "TopBar": true,
            "MenuHide": "Desktop",
            "IconSize": 120,
            "Roundness": -5,
            "Refraction": 50,
            "Spacing": 2,
            "Zoom": 150,
            "Response": 10,
            "Pins": [
                { "Id": "Files" },
                { "Id": "Win-0123456789abcdef0123456789abcdef" },
                { "Id": "abcdef0123456789abcdef0123456789", "Path": "C:\\Windows\\notepad.exe", "LinkedApp": "C:\\App\\app.exe" }
            ],
            "KnownWindowsPins": ["Win-0123456789abcdef0123456789abcdef"]
        }"#;
        let dir = std::env::temp_dir().join(format!("idock-pref-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("desktop-v1.json");
        fs::write(&path, json).unwrap();

        let mut store = PreferencesStore::new(&path);
        let prefs = store.load();
        assert!(!store.is_read_only());
        assert_eq!(prefs.finish, Finish::Frost);
        assert_eq!(prefs.tone, PanelTone::Graphite);
        assert_eq!(prefs.edge, DockEdge::Left);
        assert_eq!(prefs.menu_hide, MenuHiding::Desktop);
        assert_eq!(prefs.icon_size, 96.0);
        assert_eq!(prefs.roundness, 0.0);
        assert_eq!(prefs.spacing, 6.0);
        assert_eq!(prefs.zoom, 100.0);
        assert_eq!(prefs.response, 38.0);
        assert_eq!(prefs.pins.as_ref().unwrap().len(), 3);

        // Save roundtrip
        assert!(store.save(&prefs));
        let mut store2 = PreferencesStore::new(&path);
        let reloaded = store2.load();
        assert_eq!(prefs, reloaded);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn preserves_damaged_or_unknown_version_as_readonly() {
        let dir = std::env::temp_dir().join(format!("idock-pref-ro-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("desktop-v1.json");
        fs::write(&path, r#"{"Version": 2, "Finish": "Liquid"}"#).unwrap();

        let mut store = PreferencesStore::new(&path);
        let prefs = store.load();
        assert!(store.is_read_only());
        assert_eq!(prefs, DesktopPreferences::default());
        assert!(!store.save(&prefs));
        assert!(fs::read_to_string(&path).unwrap().contains("\"Version\": 2"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_duplicate_pin_ids_and_invalid_linked_app() {
        let dir = std::env::temp_dir().join(format!("idock-pref-dup-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("dup.json");
        fs::write(
            &path,
            r#"{"Version":1,"Pins":[{"Id":"Files"},{"Id":"Files"}]}"#,
        )
        .unwrap();
        let mut store = PreferencesStore::new(&path);
        let _ = store.load();
        assert!(store.is_read_only());

        let path2 = dir.join("badlink.json");
        fs::write(
            &path2,
            r#"{"Version":1,"Pins":[{"Id":"Files","LinkedApp":"\\\\server\\share\\a.exe"}]}"#,
        )
        .unwrap();
        let mut store2 = PreferencesStore::new(&path2);
        let _ = store2.load();
        assert!(store2.is_read_only());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn heals_legacy_path_id_and_allows_unpinning_files() {
        let dir = std::env::temp_dir().join(format!("idock-pref-heal-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("desktop-v1.json");
        fs::write(
            &path,
            r#"{
                "Version": 1,
                "AppSwitcher": true,
                "StageManager": true,
                "Pins": [
                    { "Id": "C:\\App\\demo.exe", "Path": "C:\\App\\demo.exe" }
                ]
            }"#,
        )
        .unwrap();
        let mut store = PreferencesStore::new(&path);
        let prefs = store.load();
        assert!(!store.is_read_only());
        assert!(prefs.app_switcher);
        assert!(prefs.stage_manager);
        let pins = prefs.pins.as_ref().unwrap();
        assert_eq!(pins.len(), 1);
        assert!(is_guid_n(&pins[0].id));
        assert_ne!(pins[0].id, "Files");

        // Empty Pins array (Files unpinned) must round-trip cleanly without re-adding Files
        let mut empty = prefs.clone();
        empty.pins = Some(Vec::new());
        assert!(store.save(&empty));
        let mut store2 = PreferencesStore::new(&path);
        let reloaded = store2.load();
        assert!(!store2.is_read_only());
        assert_eq!(reloaded.pins.as_deref(), Some(&[][..]));

        let _ = fs::remove_dir_all(&dir);
    }
}
