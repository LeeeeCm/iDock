use idock_core::layout::DockEdge;
use idock_core::preferences::{DesktopPreferences, Finish, IslandStyle, MenuHiding, PanelTone};

pub(super) const PAGES: [(&str, &str); 9] = [
    (
        "外观与材质",
        "调整表面、配色和折射。方案不会改变固定项与快捷键。",
    ),
    ("程序坞", "选择停靠位置，调整图标的大小与间距。"),
    ("动效与交互", "调整悬停放大与窗口点击方式。"),
    ("菜单栏与托盘", "管理菜单栏、通知图标与 Windows 任务栏。"),
    ("灵动岛", "在各显示器上显示媒体、日历和倒计时。"),
    ("窗口管理", "设置预览与台前调度，按显示器独立工作。"),
    ("搜索与快捷键", "选择搜索入口与切换窗口的快捷键。"),
    (
        "性能与资源",
        "查看当前实际合成路径，选择下次启动时使用的模式。",
    ),
    ("系统与更新", "管理登录启动与版本更新。"),
];

pub(super) struct Preset(pub &'static str, Finish, f64, f64, bool, f64);
pub(super) const PRESETS: &[Preset] = &[
    Preset("通透", Finish::Liquid, 58., 78., true, 32.),
    Preset("轻盈", Finish::Frost, 72., 44., true, 24.),
    Preset("深邃", Finish::Black, 54., 60., true, 28.),
    Preset("极简", Finish::Clear, 42., 0., true, 20.),
    Preset("专注", Finish::Black, 30., 0., false, 20.),
    Preset("节能", Finish::Clear, 46., 0., false, 16.),
];

impl Preset {
    pub fn apply(&self, p: &mut DesktopPreferences) {
        p.finish = self.1;
        p.roundness = self.2;
        p.refraction = self.3;
        p.magnify = self.4;
        p.zoom = self.5;
        p.tone = PanelTone::System;
    }
    pub fn matches(&self, p: &DesktopPreferences) -> bool {
        p.finish == self.1
            && p.roundness == self.2
            && p.refraction == self.3
            && p.magnify == self.4
            && p.zoom == self.5
            && p.tone == PanelTone::System
    }
}
pub(super) fn copy_appearance(from: &DesktopPreferences, to: &mut DesktopPreferences) {
    to.finish = from.finish;
    to.roundness = from.roundness;
    to.refraction = from.refraction;
    to.magnify = from.magnify;
    to.zoom = from.zoom;
    to.tone = from.tone;
}

#[derive(Clone, Copy)]
pub(super) enum Kind {
    Toggle(
        fn(&DesktopPreferences) -> bool,
        fn(&mut DesktopPreferences, bool),
    ),
    Choice(
        &'static [&'static str],
        fn(&DesktopPreferences) -> usize,
        fn(&mut DesktopPreferences, usize),
    ),
    Slider(
        u16,
        u16,
        &'static str,
        fn(&DesktopPreferences) -> f64,
        fn(&mut DesktopPreferences, f64),
    ),
    Presets,
    Replace,
    Login,
    Update,
    Tray,
}
impl Kind {
    pub fn read(self, p: &DesktopPreferences) -> Option<usize> {
        match self {
            Self::Choice(_, read, _) => Some(read(p)),
            Self::Toggle(read, _) => Some(usize::from(read(p))),
            Self::Slider(_, _, _, read, _) => Some(read(p).round() as usize),
            _ => None,
        }
    }
    pub fn max(self) -> usize {
        match self {
            Self::Choice(names, ..) => names.len() - 1,
            Self::Slider(_, max, ..) => max as usize,
            _ => 1,
        }
    }
    pub fn write(self, p: &mut DesktopPreferences, n: usize) {
        let n = n.min(self.max());
        match self {
            Self::Choice(_, _, write) => write(p, n),
            Self::Toggle(_, write) => write(p, n != 0),
            Self::Slider(min, _, _, _, write) => write(p, n.max(min as usize) as f64),
            _ => {}
        }
    }
}

pub(super) struct Entry {
    pub page: usize,
    pub name: &'static str,
    pub note: &'static str,
    pub keywords: &'static str,
    pub kind: Kind,
}

macro_rules! setting {
    ($page:literal,$name:literal,$note:literal,$keys:literal,$kind:expr) => {
        Entry {
            page: $page,
            name: $name,
            note: $note,
            keywords: $keys,
            kind: $kind,
        }
    };
}
macro_rules! toggle {
    ($field:ident) => {
        Kind::Toggle(|p| p.$field, |p, v| p.$field = v)
    };
}
macro_rules! slider {
    ($field:ident,$lo:literal,$hi:literal,$unit:literal) => {
        Kind::Slider($lo, $hi, $unit, |p| p.$field, |p, v| p.$field = v)
    };
}
macro_rules! choice {
    ($field:ident, $($label:literal => $value:path),+)=>{
        Kind::Choice(&[$($label),+],|p|[$($value),+].iter().position(|v|*v==p.$field).unwrap_or(0),
            |p,i|p.$field=[$($value),+][i])
    }
}

pub(super) static ENTRIES: &[Entry] = &[
    setting!(
        0,
        "外观方案",
        "节能方案使用无界并关闭悬停放大，不切换合成设备。",
        "通透 轻盈 深邃 极简 专注 节能 preset style theme 主题",
        Kind::Presets
    ),
    setting!(
        0,
        "材质",
        "保留按位置采样的文字反差。",
        "玻璃 液态 磨砂 曜石黑 无界 glass liquid frost black clear material",
        choice!(finish,"液态玻璃"=>Finish::Liquid,"磨砂"=>Finish::Frost,"曜石黑"=>Finish::Black,"无界"=>Finish::Clear)
    ),
    setting!(
        0,
        "面板配色",
        "无界材质使用此设置。",
        "色调 自动 亮色 暗色 tone light dark",
        choice!(tone,"自动"=>PanelTone::System,"雾白"=>PanelTone::Mist,"石墨灰"=>PanelTone::Graphite)
    ),
    setting!(
        0,
        "圆角",
        "调整程序坞与面板轮廓。",
        "roundness corner",
        slider!(roundness, 0, 100, "%")
    ),
    setting!(
        0,
        "折射强度",
        "液态玻璃使用此设置。",
        "refraction lens",
        slider!(refraction, 0, 100, "%")
    ),
    setting!(
        1,
        "停靠位置",
        "移动程序坞至屏幕边缘。",
        "dock edge position 方向",
        choice!(edge,"左侧"=>DockEdge::Left,"顶部"=>DockEdge::Top,"右侧"=>DockEdge::Right,"底部"=>DockEdge::Bottom)
    ),
    setting!(
        1,
        "图标大小",
        "使用与显示器缩放无关的尺寸。",
        "dock icon size",
        slider!(icon_size, 24, 96, " DIP")
    ),
    setting!(
        1,
        "图标间距",
        "",
        "spacing gap dock",
        slider!(spacing, 6, 24, " DIP")
    ),
    setting!(
        1,
        "显示运行指示点",
        "",
        "running indicator dot",
        toggle!(indicators)
    ),
    setting!(
        1,
        "保留最近使用的应用",
        "在分隔线后显示最多三个已关闭、未固定的应用。",
        "recent apps",
        toggle!(recent_apps)
    ),
    setting!(1, "横向程序坞显示日期和时间", "", "clock calendar 时钟", toggle!(dock_clock)),
    setting!(
        1,
        "桌面上自动隐藏程序坞",
        "",
        "auto hide dock",
        toggle!(auto_hide_dock)
    ),
    setting!(1, "回收站", "", "trash recycle bin", toggle!(recycle_bin)),
    setting!(
        2,
        "悬停放大",
        "鼠标经过时连续放大相邻图标。",
        "hover magnify magnification",
        toggle!(magnify)
    ),
    setting!(2, "放大幅度", "", "zoom scale", slider!(zoom, 10, 100, "%")),
    setting!(
        2,
        "响应速度",
        "",
        "speed motion response",
        slider!(response, 38, 100, "")
    ),
    setting!(
        2,
        "使用 Windows 点击方式",
        "",
        "click mouse",
        toggle!(windows_click)
    ),
    setting!(
        3,
        "替换 Windows 任务栏",
        "关闭即可恢复原生任务栏。紧急恢复：Ctrl+Alt+Shift+D。",
        "taskbar 任务条 接管 还原 任务栏快捷键 ctrl+alt+shift+d rescue",
        Kind::Replace
    ),
    setting!(3, "顶部菜单栏", "", "top bar menubar", toggle!(top_bar)),
    setting!(
        3,
        "将时间和状态图标移到左侧",
        "日期、时间、音量、网络和电池跟随当前应用名称。",
        "clock date battery network volume left 时钟 菜单栏",
        toggle!(status_on_left)
    ),
    setting!(
        3,
        "最大化时隐藏菜单栏",
        "",
        "maximize hide",
        toggle!(hide_menu_on_maximize)
    ),
    setting!(
        3,
        "菜单栏隐藏方式",
        "",
        "menu hiding",
        choice!(menu_hide,"仅全屏"=>MenuHiding::FullScreen,"仅桌面"=>MenuHiding::Desktop,"始终"=>MenuHiding::Always,"永不"=>MenuHiding::Never)
    ),
    setting!(
        3,
        "系统托盘",
        "查看通知区域。",
        "托盘图标 notification tray 任务栏",
        Kind::Tray
    ),
    setting!(
        4,
        "灵动岛样式",
        "全屏时仅隐藏当前屏幕的灵动岛。",
        "dynamic island notch capsule 刘海 胶囊 关闭",
        choice!(island,"关闭"=>IslandStyle::Off,"刘海"=>IslandStyle::Notch,"胶囊"=>IslandStyle::Capsule)
    ),
    setting!(
        5,
        "窗口预览",
        "悬停程序坞图标时显示。",
        "preview thumbnail",
        toggle!(window_previews)
    ),
    setting!(
        5,
        "台前调度",
        "每屏最多显示五个应用组。",
        "stage manager 窗口分组",
        toggle!(stage_manager)
    ),
    setting!(
        5,
        "全屏时允许使用程序坞和菜单栏",
        "",
        "fullscreen",
        toggle!(allow_in_fullscreen)
    ),
    setting!(
        6,
        "程序坞搜索入口",
        "接管任务栏时也可使用 Win+S。",
        "search spotlight win+s 任务栏快捷键",
        toggle!(search)
    ),
    setting!(6, "任务视图入口", "", "task view", toggle!(task_view)),
    setting!(
        6,
        "应用切换",
        "Alt+Tab",
        "alt+tab switcher",
        toggle!(app_switcher)
    ),
    setting!(
        6,
        "窗口总览",
        "Win+Tab",
        "win+tab overview",
        toggle!(window_overview)
    ),
    setting!(
        7,
        "低内存模式",
        "软件合成可能影响高刷新率流畅度。内存变化取决于设备。",
        "low memory cpu gpu 性能 软件合成 节省内存",
        toggle!(low_memory)
    ),
    setting!(
        8,
        "开机自启动",
        "登录 Windows 时启动 iDock。",
        "login startup autostart 开机启动",
        Kind::Login
    ),
    setting!(
        8,
        "检查更新",
        "发现新版时下载并验证安装包。",
        "update 版本 升级",
        Kind::Update
    ),
];

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| {
            match c {
                '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
                _ => c,
            }
            .to_ascii_lowercase()
        })
        .collect()
}

pub(super) fn search(text: &str) -> Vec<usize> {
    let q = normalize(text);
    if q.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<_> = ENTRIES
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let score = [e.name, e.keywords, e.note, PAGES[e.page].0]
                .iter()
                .position(|field| normalize(field).contains(&q))?;
            Some((score, i))
        })
        .collect();
    found.sort_unstable();
    found.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bilingual_search_returns_navigable_settings() {
        for query in ["任务栏", "任务条", "ＴＡＳＫ　ＢＡＲ", "Taskbar"] {
            assert!(
                search(query)
                    .iter()
                    .any(|&i| matches!(ENTRIES[i].kind, Kind::Replace))
            );
        }
        assert!(
            search("ｗｉｎ＋ｔａｂ")
                .iter()
                .any(|&i| ENTRIES[i].name == "窗口总览")
        );
        assert!(search("no-such-setting").is_empty());
        assert_eq!(search("").len(), 0);
    }

    #[test]
    fn presets_and_undo_change_only_appearance() {
        let original = DesktopPreferences {
            pins: Some(vec![idock_core::preferences::SavedPin {
                id: "example".into(),
                path: Some("example.lnk".into()),
                folder: false,
                separate: true,
                linked_app: Some("test".into()),
                package_id: Some("pkg".into()),
            }]),
            edge: DockEdge::Right,
            app_switcher: true,
            window_overview: true,
            low_memory: true,
            top_bar: false,
            ..Default::default()
        };
        let mut appearances = Vec::new();
        for preset in PRESETS {
            let mut next = original.clone();
            preset.apply(&mut next);
            assert_eq!(next.clone().clamped(), next);
            assert!(!appearances.contains(&next));
            appearances.push(next.clone());
            copy_appearance(&original, &mut next);
            assert_eq!(next, original);
        }
    }

    #[test]
    fn catalog_is_complete_and_options_are_reversible() {
        for page in 0..PAGES.len() {
            assert!(ENTRIES.iter().any(|e| e.page == page));
        }
        for entry in ENTRIES {
            let mut prefs = DesktopPreferences::default();
            if let Some(old) = entry.kind.read(&prefs) {
                let last = entry.kind.max();
                entry.kind.write(&mut prefs, last);
                assert_eq!(entry.kind.read(&prefs), Some(last));
                entry.kind.write(&mut prefs, old);
                assert_eq!(prefs, DesktopPreferences::default());
            }
        }
    }
}
