use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundState {
    pub level: u8,
    pub muted: bool,
}

/// Core Audio COM default render endpoint volume & mute access matching `SystemSound.cs`.
pub fn access_sound(level: Option<u8>, mute: Option<bool>) -> Option<SoundState> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let res = (|| -> Option<SoundState> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
            if let Some(m) = mute {
                let _ = endpoint.SetMute(m, std::ptr::null());
            }
            if let Some(lvl) = level {
                let scalar = (lvl.min(100) as f32) / 100.0;
                let _ = endpoint.SetMasterVolumeLevelScalar(scalar, std::ptr::null());
            }
            let actual = endpoint.GetMasterVolumeLevelScalar().ok()?;
            let muted = endpoint.GetMute().ok()?.as_bool();
            Some(SoundState {
                level: (actual * 100.0).round().clamp(0.0, 100.0) as u8,
                muted,
            })
        })();
        if com.is_ok() {
            CoUninitialize();
        }
        res
    }
}
