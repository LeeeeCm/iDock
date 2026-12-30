use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegSetValueExW,
};
use windows_core::PCWSTR;

use crate::shell_link::{has_reparse_point, read_shortcut};
use crate::taskbar::wide;

const DISABLED_VALUE: &str = "LoginDisabled";
const LINK_NAME: &str = "iDock.lnk";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginStartupState {
    pub enabled: bool,
    pub editable: bool,
    pub help: Option<String>,
}

/// Bidirectional sync between `%APPDATA%\...\Startup\iDock.lnk` and
/// `HKCU\Software\iDock\Preferences\LoginDisabled` matching `LoginStartup.cs`.
pub struct LoginStartup {
    executable: String,
    programs: PathBuf,
    startup: PathBuf,
    preference_key: String,
}

impl LoginStartup {
    pub fn new(
        executable: impl Into<String>,
        programs: impl Into<PathBuf>,
        startup: impl Into<PathBuf>,
        preference_key: impl Into<String>,
    ) -> Self {
        Self {
            executable: executable.into(),
            programs: programs.into(),
            startup: startup.into(),
            preference_key: preference_key.into(),
        }
    }

    pub fn for_user() -> Self {
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_default();
        let programs = appdata.join("Microsoft").join("Windows").join("Start Menu").join("Programs");
        let startup = programs.join("Startup");
        Self::new(exe, programs, startup, r"Software\iDock\Preferences")
    }

    fn matches(&self, link: &Path) -> bool {
        if !link.exists() || has_reparse_point(link) {
            return false;
        }
        let Some(target) = read_shortcut(link) else {
            return false;
        };
        target.arguments.trim() == "--replace"
            && target.path.eq_ignore_ascii_case(&self.executable)
    }

    pub fn read(&self) -> LoginStartupState {
        let startup_str = self.startup.to_string_lossy();
        let programs_str = self.programs.to_string_lossy();
        if !idock_core::preferences::is_fully_qualified_windows_path(&startup_str)
            || !idock_core::preferences::is_fully_qualified_windows_path(&programs_str)
        {
            return LoginStartupState {
                enabled: false,
                editable: false,
                help: Some("无法访问启动目录".into()),
            };
        }
        let link = self.startup.join(LINK_NAME);
        if link.exists() {
            return if self.matches(&link) {
                LoginStartupState {
                    enabled: true,
                    editable: true,
                    help: None,
                }
            } else {
                LoginStartupState {
                    enabled: false,
                    editable: false,
                    help: Some("启动目录中已有其他同名快捷方式".into()),
                }
            };
        }
        if self.matches(&self.programs.join(LINK_NAME)) {
            LoginStartupState {
                enabled: false,
                editable: true,
                help: None,
            }
        } else {
            LoginStartupState {
                enabled: false,
                editable: false,
                help: Some("请先安装 iDock，再设置开机自启动".into()),
            }
        }
    }

    pub fn set(&self, enable: bool) -> LoginStartupState {
        let initial = self.read();
        if !initial.editable || initial.enabled == enable {
            return initial;
        }
        let destination = self.startup.join(LINK_NAME);
        let op: Result<(), ()> = (|| {
            let sub = wide(&self.preference_key);
            let val = wide(DISABLED_VALUE);
            let mut key = HKEY::default();
            unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(sub.as_ptr()),
                    Some(0),
                    PCWSTR::null(),
                    REG_OPTION_NON_VOLATILE,
                    KEY_SET_VALUE,
                    None,
                    &mut key,
                    None,
                )
                .ok()
                .map_err(|_| ())?;
            }

            let inner = (|| -> Result<(), ()> {
                if enable {
                    let source = self.programs.join(LINK_NAME);
                    if !self.matches(&source) {
                        return Err(());
                    }
                    fs::create_dir_all(&self.startup).map_err(|_| ())?;
                    if destination.exists() {
                        return Err(());
                    }
                    fs::copy(&source, &destination).map_err(|_| ())?;
                    if !self.matches(&destination) {
                        if self.matches(&destination) {
                            let _ = fs::remove_file(&destination);
                        }
                        return Err(());
                    }
                    unsafe {
                        let _ = RegDeleteValueW(key, PCWSTR(val.as_ptr()));
                    }
                } else {
                    if !self.matches(&destination) {
                        return Err(());
                    }
                    let one = wide("1");
                    let bytes: &[u8] = unsafe {
                        std::slice::from_raw_parts(one.as_ptr().cast::<u8>(), one.len() * 2)
                    };
                    unsafe {
                        RegSetValueExW(key, PCWSTR(val.as_ptr()), Some(0), REG_SZ, Some(bytes))
                            .ok()
                            .map_err(|_| ())?;
                    }
                    if fs::remove_file(&destination).is_err() {
                        unsafe {
                            let _ = RegDeleteValueW(key, PCWSTR(val.as_ptr()));
                        }
                        return Err(());
                    }
                }
                Ok(())
            })();

            unsafe {
                let _ = RegCloseKey(key);
            }
            inner
        })();

        match op {
            Ok(()) => self.read(),
            Err(()) => {
                let mut state = self.read();
                state.help = Some("未能更改启动项，请检查权限后重试".into());
                state
            }
        }
    }
}
