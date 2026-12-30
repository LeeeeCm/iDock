use super::*;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows_core::Result;

#[derive(Default)]
pub(super) struct Track {
    pub revision: u64,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position: i64,
    pub duration: i64,
    pub cover: Option<(u64, IconBitmap)>,
    pub enabled: [bool; 4],
}
#[derive(Clone, Copy)]
pub(super) enum Command {
    Prev,
    Toggle,
    Next,
    Seek(i64),
    Level(u8),
    Mute(bool),
}
pub(super) enum Event {
    Track(Option<Track>),
    Sound(SoundState),
    Error,
}
pub(super) struct Worker {
    pub meter_visible: Arc<AtomicBool>,
    pub levels: Arc<Mutex<[f32; 5]>>,
    pub tx: Sender<Command>,
    pub rx: Receiver<Event>,
}
impl Worker {
    pub fn new() -> Self {
        let (tx, commands) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let levels = Arc::new(Mutex::new([0.; 5]));
        let meter_visible = Arc::new(AtomicBool::new(false));
        let enabled = meter_visible.clone();
        let peaks = levels.clone();
        std::thread::spawn(move || {
            let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
            let mut manager = None;
            let mut previous = None;
            let mut last = Instant::now() - Duration::from_secs(5);
            let mut sound = None;
            let mut meter = None;
            let mut last_volume = last;
            let mut refresh_meter = last;
            let mut revision = 0;
            loop {
                if last.elapsed() >= Duration::from_secs(1) {
                    last = Instant::now();
                    if manager.is_none() {
                        manager = Manager::RequestAsync().and_then(|op| op.get()).ok();
                    }
                    let current = manager
                        .as_ref()
                        .and_then(|m| read(m, &mut previous, &mut revision).ok());
                    if current.is_none() {
                        previous = None;
                    }
                    if events.send(Event::Track(current)).is_err() {
                        break;
                    }
                }
                let active = enabled.load(Ordering::Relaxed);
                if active {
                    if refresh_meter.elapsed() >= Duration::from_secs(4) {
                        meter = audio::OutputMeter::open();
                        refresh_meter = Instant::now();
                    }
                    let peak = meter
                        .as_ref()
                        .and_then(audio::OutputMeter::peak)
                        .unwrap_or(0.);
                    if let Ok(mut levels) = peaks.lock() {
                        levels.rotate_left(1);
                        levels[4] = peak.clamp(0., 1.).sqrt();
                    }
                } else {
                    meter = None;
                    refresh_meter = Instant::now() - Duration::from_secs(5);
                }
                let cmd = match commands.recv_timeout(Duration::from_millis(if active {
                    40
                } else {
                    200
                })) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => None,
                };
                let (level, mute) = match cmd {
                    Some(Command::Level(v)) => (Some(v), None),
                    Some(Command::Mute(v)) => (None, Some(v)),
                    Some(c) => {
                        if !manager
                            .as_ref()
                            .is_some_and(|m| control(m, c).unwrap_or(false))
                        {
                            let _ = events.send(Event::Error);
                        }
                        last = Instant::now() - Duration::from_secs(2);
                        (None, None)
                    }
                    None => (None, None),
                };
                if level.is_none()
                    && mute.is_none()
                    && last_volume.elapsed() < Duration::from_millis(190)
                {
                    continue;
                }
                last_volume = Instant::now();
                if let Some(s) = audio::access_sound(level, mute) {
                    if Some(s) != sound {
                        sound = Some(s);
                        if events.send(Event::Sound(s)).is_err() {
                            break;
                        }
                    }
                } else if level.is_some() || mute.is_some() {
                    let _ = events.send(Event::Error);
                }
            }
            drop(meter);
            drop(manager);
            if initialized {
                unsafe { RoUninitialize() }
            }
        });
        Self {
            tx,
            rx,
            levels,
            meter_visible,
        }
    }
}
fn control(m: &Manager, c: Command) -> Result<bool> {
    let s = m.GetCurrentSession()?;
    match c {
        Command::Prev => s.TrySkipPreviousAsync()?,
        Command::Toggle => s.TryTogglePlayPauseAsync()?,
        Command::Next => s.TrySkipNextAsync()?,
        Command::Seek(t) => s.TryChangePlaybackPositionAsync(t)?,
        _ => return Ok(false),
    }
    .get()
}
fn read(
    m: &Manager,
    previous: &mut Option<(String, String, String)>,
    revision: &mut u64,
) -> Result<Track> {
    let s = m.GetCurrentSession()?;
    let info = s.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let props = s.TryGetMediaPropertiesAsync()?.get()?;
    let title = props.Title()?.to_string_lossy();
    let artist = props.Artist()?.to_string_lossy();
    let key = (
        s.SourceAppUserModelId()?.to_string_lossy(),
        title.clone(),
        artist.clone(),
    );
    let mut cover = None;
    if previous.as_ref() != Some(&key) {
        *previous = Some(key);
        *revision += 1;
        cover = props
            .Thumbnail()
            .and_then(|t| thumbnail(t))
            .ok()
            .map(|b| (*revision, b));
    }
    let mut t = Track {
        revision: *revision,
        title,
        artist,
        playing: info.PlaybackStatus()? == Status::Playing,
        cover,
        enabled: [
            controls.IsPreviousEnabled()?,
            controls.IsPlayPauseToggleEnabled()?,
            controls.IsNextEnabled()?,
            controls.IsPlaybackPositionEnabled()?,
        ],
        ..Default::default()
    };
    if let Ok(line) = s.GetTimelineProperties() {
        t.duration = line.EndTime()?.Duration.max(0);
        t.position = line.Position()?.Duration.clamp(0, t.duration);
    }
    Ok(t)
}
fn thumbnail(
    reference: windows::Storage::Streams::IRandomAccessStreamReference,
) -> Result<IconBitmap> {
    use windows::Graphics::Imaging::*;
    let stream = reference.OpenReadAsync()?.get()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(128)?;
    transform.SetScaledHeight(128)?;
    let data = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .get()?;
    let bytes = data.DetachPixelData()?;
    if bytes.len() != 128 * 128 * 4
        || !bytes
            .chunks_exact(4)
            .any(|p| p[3] > 32 && p[..3].iter().any(|v| *v > 25))
    {
        return Err(windows_core::Error::empty());
    }
    Ok(IconBitmap {
        width: 128,
        height: 128,
        bgra: bytes.to_vec(),
    })
}
