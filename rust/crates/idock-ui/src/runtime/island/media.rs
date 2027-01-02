use super::*;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows_core::Result;

#[derive(Default)]
pub(super) struct Track {
    pub revision: u64,
    pub sources: usize,
    pub source: usize,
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
    Playback(u64, usize),
    Seek(u64, i64),
    Switch(u64),
    PausePolling(bool),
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
            let mut selected = None;
            let mut displayed = None;
            let mut paused = false;
            loop {
                if paused {
                    meter = None;
                    match commands.recv() {
                        Ok(Command::PausePolling(false)) => {
                            paused = false;
                            last = Instant::now() - Duration::from_secs(2);
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    }
                    continue;
                }
                if last.elapsed() >= Duration::from_secs(1) {
                    last = Instant::now();
                    if manager.is_none() {
                        manager = Manager::RequestAsync().and_then(|op| op.get()).ok();
                    }
                    let current = manager.as_ref().and_then(|m| {
                        read(
                            m,
                            &mut selected,
                            &mut previous,
                            &mut revision,
                            &mut displayed,
                        )
                        .ok()
                    });
                    if current.is_none() {
                        previous = None;
                        displayed = None;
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
                    Some(Command::PausePolling(value)) => {
                        paused = value;
                        continue;
                    }
                    Some(Command::Switch(id)) => {
                        if id == revision
                            && let (Some(m), Some((app, _, _))) = (&manager, &previous)
                        {
                            selected = next_source(&sources(m), app);
                            last = Instant::now() - Duration::from_secs(2);
                        }
                        continue;
                    }
                    Some(c) => {
                        if !displayed
                            .as_ref()
                            .is_some_and(|s| control(s, revision, c).unwrap_or(false))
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
            drop(displayed);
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
fn sources(manager: &Manager) -> Vec<(String, Session)> {
    let mut apps = Vec::new();
    if let Ok(sessions) = manager.GetSessions() {
        for session in sessions {
            if let Ok(id) = session.SourceAppUserModelId() {
                let id = id.to_string_lossy();
                if !id.is_empty() && !apps.iter().any(|(app, _)| app == &id) {
                    apps.push((id, session));
                }
            }
        }
    }
    apps
}

fn next_source<T>(apps: &[(String, T)], current: &str) -> Option<String> {
    let i = apps.iter().position(|(id, _)| id == current)?;
    (apps.len() > 1).then(|| apps[(i + 1) % apps.len()].0.clone())
}

#[test]
fn source_switch_wraps_and_disappearing_apps_return_to_system() {
    let apps = [("A".into(), ()), ("B".into(), ())];
    assert_eq!(next_source(&apps, "B").as_deref(), Some("A"));
    assert_eq!(next_source(&apps, "A").as_deref(), Some("B"));
    assert_eq!(next_source(&apps, "C"), None);
    assert_eq!(next_source(&apps[..1], "A"), None);
}

fn control(s: &Session, revision: u64, c: Command) -> Result<bool> {
    match c {
        Command::Playback(id, 0) if id == revision => s.TrySkipPreviousAsync()?,
        Command::Playback(id, 1) if id == revision => s.TryTogglePlayPauseAsync()?,
        Command::Playback(id, 2) if id == revision => s.TrySkipNextAsync()?,
        Command::Seek(id, t) if id == revision => s.TryChangePlaybackPositionAsync(t)?,
        _ => return Ok(false),
    }
    .get()
}

fn read(
    m: &Manager,
    selected: &mut Option<String>,
    previous: &mut Option<(String, String, String)>,
    revision: &mut u64,
    displayed: &mut Option<Session>,
) -> Result<Track> {
    let apps = sources(m);
    let s = match apps.iter().find(|(app, _)| Some(app) == selected.as_ref()) {
        Some((_, session)) => session.clone(),
        None => {
            *selected = None;
            m.GetCurrentSession()?
        }
    };
    let app = s.SourceAppUserModelId()?.to_string_lossy();
    let source = apps.iter().position(|(id, _)| id == &app);
    let info = s.GetPlaybackInfo()?;
    let controls = info.Controls()?;
    let props = s.TryGetMediaPropertiesAsync()?.get()?;
    let title = props.Title()?.to_string_lossy();
    let artist = props.Artist()?.to_string_lossy();
    let key = (app, title.clone(), artist.clone());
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
        sources: if source.is_some() { apps.len() } else { 0 },
        source: source.unwrap_or(0),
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
    *displayed = Some(s);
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
        bgra: bytes.to_vec().into(),
    })
}
