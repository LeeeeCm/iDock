use std::collections::HashSet;
use std::ffi::c_void;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    DOT11_BSS_TYPE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_PARAMETERS,
    WLAN_INTERFACE_INFO_LIST, WlanCloseHandle, WlanConnect, WlanDisconnect, WlanEnumInterfaces,
    WlanFreeMemory, WlanGetAvailableNetworkList, WlanOpenHandle, WlanScan, dot11_BSS_type_infrastructure,
    wlan_connection_mode_profile, wlan_connection_mode_temporary_profile,
};
use windows_core::{GUID, PCWSTR};

use crate::taskbar::wide;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WirelessNetwork {
    pub adapter: GUID,
    pub hex: String,
    pub name: String,
    pub profile: String,
    pub signal: u32,
    pub connected: bool,
    pub secured: bool,
    pub auth: i32,
    pub cipher: i32,
    pub available: bool,
}

impl WirelessNetwork {
    pub fn needs_password(&self) -> bool {
        self.secured && self.profile.is_empty()
    }

    pub fn supported(&self) -> bool {
        self.available
            && (!self.profile.is_empty()
                || (self.auth == 7 && self.cipher == 4)
                || (!self.secured && self.auth == 1))
    }

    pub fn detail(&self) -> &'static str {
        if self.connected {
            "已连接"
        } else if !self.available {
            "当前不可用"
        } else if !self.profile.is_empty() {
            "已保存"
        } else if !self.supported() {
            "需要系统配置"
        } else if self.secured {
            "WPA2 个人级"
        } else {
            "开放网络"
        }
    }
}

/// Safe WLAN access matching `NetworkAccess.cs`: reads advertised SSIDs and profile names only;
/// never queries, logs, or writes saved Wi-Fi keys to disk.
pub struct NetworkAccess {
    client: HANDLE,
}

impl NetworkAccess {
    pub fn open() -> Option<Self> {
        let mut negotiated = 0u32;
        let mut handle = HANDLE::default();
        let code = unsafe { WlanOpenHandle(2, None, &mut negotiated, &mut handle) };
        if code == 0 && !handle.is_invalid() {
            Some(Self { client: handle })
        } else {
            None
        }
    }

    pub fn list(&self, refresh: bool) -> Vec<WirelessNetwork> {
        let mut if_list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if unsafe { WlanEnumInterfaces(self.client, None, &mut if_list) } != 0 || if_list.is_null() {
            return Vec::new();
        }
        let mut adapters = Vec::new();
        unsafe {
            let count = (*if_list).dwNumberOfItems as usize;
            let slice = std::slice::from_raw_parts((*if_list).InterfaceInfo.as_ptr(), count);
            for item in slice {
                adapters.push(item.InterfaceGuid);
            }
            WlanFreeMemory(if_list.cast::<c_void>());
        }

        let mut list = Vec::new();
        for adapter in adapters {
            if refresh {
                unsafe {
                    let _ = WlanScan(self.client, &adapter, None, None, None);
                }
                thread::sleep(Duration::from_millis(1200));
            }
            let mut net_list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            if unsafe {
                WlanGetAvailableNetworkList(self.client, &adapter, 0, None, &mut net_list)
            } != 0
                || net_list.is_null()
            {
                continue;
            }
            unsafe {
                let count = (*net_list).dwNumberOfItems as usize;
                let nets = std::slice::from_raw_parts((*net_list).Network.as_ptr(), count);
                for n in nets {
                    let ssid_len = n.dot11Ssid.uSSIDLength as usize;
                    if n.dot11BssType != dot11_BSS_type_infrastructure || ssid_len == 0 || ssid_len > 32 {
                        continue;
                    }
                    let ssid_bytes = &n.dot11Ssid.ucSSID[..ssid_len];
                    let hex: String = ssid_bytes.iter().map(|b| format!("{b:02X}")).collect();
                    let name = String::from_utf8_lossy(ssid_bytes)
                        .replace(['\r', '\n'], " ");
                    let prof_end = n
                        .strProfileName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(n.strProfileName.len());
                    let profile = String::from_utf16_lossy(&n.strProfileName[..prof_end]);
                    list.push(WirelessNetwork {
                        adapter,
                        hex,
                        name,
                        profile,
                        signal: n.wlanSignalQuality,
                        connected: (n.dwFlags & 1) != 0,
                        secured: n.bSecurityEnabled.as_bool(),
                        auth: n.dot11DefaultAuthAlgorithm.0,
                        cipher: n.dot11DefaultCipherAlgorithm.0,
                        available: n.bNetworkConnectable.as_bool(),
                    });
                }
                WlanFreeMemory(net_list.cast::<c_void>());
            }
        }

        list.sort_by(|a, b| {
            b.connected
                .cmp(&a.connected)
                .then_with(|| (!b.profile.is_empty()).cmp(&(!a.profile.is_empty())))
                .then_with(|| b.signal.cmp(&a.signal))
        });
        let mut seen = HashSet::new();
        list.retain(|n| seen.insert((n.adapter, n.hex.clone(), n.auth, n.cipher)));
        list
    }

    pub fn temporary_xml(n: &WirelessNetwork, password: &str) -> Option<String> {
        if !n.supported() || !n.profile.is_empty() {
            return None;
        }
        if n.secured {
            if !(8..=63).contains(&password.len()) || password.bytes().any(|b| !(32..=126).contains(&b)) {
                return None;
            }
        }
        let escaped_pw = xml_escape(password);
        let auth = if n.secured { "WPA2PSK" } else { "open" };
        let enc = if n.secured { "AES" } else { "none" };
        let shared = if n.secured {
            format!(
                "<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{escaped_pw}</keyMaterial></sharedKey>"
            )
        } else {
            String::new()
        };
        Some(format!(
            "<WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>iDock-{}</name><SSIDConfig><SSID><hex>{}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>manual</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{enc}</encryption><useOneX>false</useOneX></authEncryption>{shared}</security></MSM></WLANProfile>",
            n.hex, n.hex
        ))
    }

    pub fn toggle_connection(&self, n: &WirelessNetwork, password: &str) -> bool {
        if n.connected {
            return unsafe { WlanDisconnect(self.client, &n.adapter, None) } == 0;
        }
        if !n.supported() {
            return false;
        }
        let (mode, profile_str) = if n.profile.is_empty() {
            let Some(xml) = Self::temporary_xml(n, password) else {
                return false;
            };
            (wlan_connection_mode_temporary_profile, xml)
        } else {
            (wlan_connection_mode_profile, n.profile.clone())
        };
        let prof_w = wide(&profile_str);
        let params = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: mode,
            strProfile: PCWSTR(prof_w.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: DOT11_BSS_TYPE(dot11_BSS_type_infrastructure.0),
            dwFlags: 0,
        };
        if unsafe { WlanConnect(self.client, &n.adapter, &params, None) } != 0 {
            return false;
        }
        for _ in 0..20 {
            thread::sleep(Duration::from_millis(500));
            if self
                .list(false)
                .iter()
                .any(|a| a.adapter == n.adapter && a.hex == n.hex && a.connected)
            {
                return true;
            }
        }
        false
    }
}

impl Drop for NetworkAccess {
    fn drop(&mut self) {
        if !self.client.is_invalid() {
            unsafe {
                let _ = WlanCloseHandle(self.client, None);
            }
        }
    }
}

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}
