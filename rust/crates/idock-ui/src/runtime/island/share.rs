use windows::ApplicationModel::DataTransfer::{
    DataRequest, DataRequestedEventArgs, DataTransferManager,
};
use windows::Foundation::TypedEventHandler;
use windows::Storage::{IStorageItem, StorageFile};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::{
    RO_INIT_MULTITHREADED, RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize,
};
use windows::Win32::UI::Shell::IDataTransferManagerInterop;
use windows_core::{HSTRING, Interface, Result};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}
pub(super) struct Share {
    manager: DataTransferManager,
    token: i64,
    _apartment: Apartment,
}
impl Drop for Share {
    fn drop(&mut self) {
        let _ = self.manager.RemoveDataRequested(self.token);
    }
}
impl Share {
    pub fn show(hwnd: HWND, path: String) -> Result<Self> {
        unsafe {
            RoInitialize(RO_INIT_SINGLETHREADED)?;
        }
        let apartment = Apartment;
        let interop = windows_core::factory::<DataTransferManager, IDataTransferManagerInterop>()?;
        let manager: DataTransferManager = unsafe { interop.GetForWindow(hwnd)? };
        let handler = TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(
            move |_, args| {
                let request = args.ok()?.Request()?;
                let deferral = request.GetDeferral()?;
                let path = path.clone();
                std::thread::spawn(move || {
                    let _apartment = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }
                        .ok()
                        .map(|_| Apartment);
                    if populate(&request, &path).is_err() {
                        let _ = request.FailWithDisplayText(&HSTRING::from(
                            "请选择仍在原处的单个文件，文件夹请使用拖出复制。",
                        ));
                    }
                    let _ = deferral.Complete();
                });
                Ok(())
            },
        );
        let token = manager.DataRequested(&handler)?;
        let share = Self {
            manager,
            token,
            _apartment: apartment,
        };
        unsafe {
            interop.ShowShareUIForWindow(hwnd)?;
        }
        Ok(share)
    }
}
fn populate(request: &DataRequest, path: &str) -> Result<()> {
    let p = std::path::Path::new(path);
    let name = p.file_name().and_then(|s| s.to_str()).unwrap_or(path);
    let path = HSTRING::from(path);
    let item: IStorageItem = StorageFile::GetFileFromPathAsync(&path)?.get()?.cast()?;
    let items = windows_collections::IIterable::<IStorageItem>::from(vec![Some(item)]);
    let data = request.Data()?;
    data.Properties()?.SetTitle(&HSTRING::from(name))?;
    data.SetStorageItems(&items, true)
}
