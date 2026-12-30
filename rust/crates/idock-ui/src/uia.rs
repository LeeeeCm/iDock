use std::ffi::c_void;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, ProviderOptions,
    ProviderOptions_ServerSideProvider, UIA_AutomationIdPropertyId, UIA_ControlTypePropertyId,
    UIA_NamePropertyId, UIA_PaneControlTypeId, UiaHostProviderFromHwnd,
    UiaReturnRawElementProvider,
};
use windows::Win32::UI::WindowsAndMessaging::OBJID_CLIENT;
use windows_core::{BSTR, implement};

/// Lightweight Win32 UI Automation root provider for iDock surfaces (`Dock`, `MenuBar`,
/// `Settings`, `BarPanel`, `Picker`, `Gallery`) exposing stable `AutomationId` & `Name`
/// on `WM_GETOBJECT` so screen readers and smoke-test scripts can locate every iDock window.
#[implement(IRawElementProviderSimple)]
struct SurfaceUiaProvider {
    hwnd: HWND,
    automation_id: String,
    name: String,
}

impl IRawElementProviderSimple_Impl for SurfaceUiaProvider_Impl {
    fn ProviderOptions(&self) -> windows_core::Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _patternid: windows::Win32::UI::Accessibility::UIA_PATTERN_ID) -> windows_core::Result<windows_core::IUnknown> {
        Err(windows_core::Error::empty())
    }

    fn GetPropertyValue(
        &self,
        propertyid: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID,
    ) -> windows_core::Result<VARIANT> {
        if propertyid == UIA_AutomationIdPropertyId {
            return Ok(VARIANT::from(BSTR::from(self.automation_id.as_str())));
        }
        if propertyid == UIA_NamePropertyId {
            return Ok(VARIANT::from(BSTR::from(self.name.as_str())));
        }
        if propertyid == UIA_ControlTypePropertyId {
            return Ok(VARIANT::from(UIA_PaneControlTypeId.0 as i32));
        }
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> windows_core::Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.hwnd) }
    }
}

/// Handles `WM_GETOBJECT` for an iDock top-level surface window.
pub fn handle_wm_getobject(
    hwnd: isize,
    wparam: WPARAM,
    lparam: LPARAM,
    automation_id: &str,
    name: &str,
) -> Option<LRESULT> {
    if lparam.0 as i32 != OBJID_CLIENT.0 {
        return None;
    }
    let h = HWND(hwnd as *mut c_void);
    let provider: IRawElementProviderSimple = SurfaceUiaProvider {
        hwnd: h,
        automation_id: automation_id.to_string(),
        name: name.to_string(),
    }
    .into();
    Some(unsafe { UiaReturnRawElementProvider(h, wparam, lparam, &provider) })
}
