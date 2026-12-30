//! OLE reports a file drag before mouse-up, unlike WM_DROPFILES.
use super::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::{Com::*, Ole::*, SystemServices::MODIFIERKEYS_FLAGS};
use windows_core::{Ref, Result, implement};

pub(crate) const DRAG_EVENT: u32 = WM_APP + 42;
#[derive(Default)]
struct Pending {
    over: Cell<bool>,
    files: RefCell<Vec<String>>,
}
#[implement(IDropTarget)]
struct Target {
    hwnd: HWND,
    pending: Rc<Pending>,
}
fn format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}
impl Target_Impl {
    fn changed(&self, over: bool) {
        self.pending.over.set(over);
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), DRAG_EVENT, WPARAM(0), LPARAM(0));
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        point: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.changed(unsafe {
            data.ok()?.QueryGetData(&format()).is_ok()
                && (*effect & DROPEFFECT_COPY) == DROPEFFECT_COPY
        });
        self.DragOver(keys, point, effect)
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *effect = if self.pending.over.get() {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            };
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.changed(false);
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        unsafe {
            *effect = DROPEFFECT_NONE;
        }
        if !self.pending.over.replace(false) {
            return Ok(());
        }
        unsafe {
            if let Ok(mut medium) = data.ok()?.GetData(&format()) {
                if medium.tymed == TYMED_HGLOBAL.0 as u32 {
                    let paths = HostState::read_drop_paths(HDROP(medium.u.hGlobal.0));
                    if !paths.is_empty() {
                        self.pending.files.borrow_mut().extend(paths);
                        *effect = DROPEFFECT_COPY;
                    }
                }
                ReleaseStgMedium(&mut medium);
            }
        }
        self.changed(false);
        Ok(())
    }
}
pub(super) struct Registration {
    hwnd: HWND,
    pending: Rc<Pending>,
}
impl Registration {
    pub fn new(hwnd: HWND) -> Option<Self> {
        unsafe {
            OleInitialize(None).ok()?;
        }
        let pending = Rc::new(Pending::default());
        let target: IDropTarget = Target {
            hwnd,
            pending: pending.clone(),
        }
        .into();
        if unsafe { RegisterDragDrop(hwnd, &target) }.is_err() {
            unsafe {
                OleUninitialize();
            }
            return None;
        }
        Some(Self { hwnd, pending })
    }
    pub fn take(&self) -> (bool, Vec<String>) {
        (self.pending.over.get(), self.pending.files.take())
    }
}
impl Drop for Registration {
    fn drop(&mut self) {
        unsafe {
            let _ = RevokeDragDrop(self.hwnd);
            OleUninitialize();
        }
    }
}

#[cfg(test)]
impl Registration {
    pub fn exercise(&self, mut check: impl FnMut(bool)) {
        use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName};
        let path = std::env::current_exe().unwrap();
        unsafe {
            let item = SHCreateItemFromParsingName::<_, _, IShellItem>(
                PCWSTR(wide(&path.to_string_lossy()).as_ptr()),
                None,
            )
            .unwrap();
            let data: IDataObject = item.BindToHandler(None, &BHID_DataObject).unwrap();
            let target: IDropTarget = Target {
                hwnd: self.hwnd,
                pending: self.pending.clone(),
            }
            .into();
            let mut effect = DROPEFFECT_COPY;
            target
                .DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            check(true);
            target.DragLeave().unwrap();
            check(false);
            target
                .DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect)
                .unwrap();
            target
                .Drop(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &mut effect)
                .unwrap();
            assert_eq!(effect, DROPEFFECT_COPY);
            let (over, files) = self.take();
            assert!(!over);
            assert_eq!(files, [path.to_string_lossy()]);
        }
    }
}
