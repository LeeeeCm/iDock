use idock_core::layout::PixelRect;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, HDC, ReleaseDC};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::buffers::{FramePixels, GlassBuffers};
use crate::capture::DesktopPixels;
use crate::lens::{GlassRegion, LiveLens};

pub type SurfaceId = u64;
pub type PixelFixture = Arc<dyn Fn(PixelRect, &mut dyn FnMut(&[u32])) -> bool + Send + Sync>;

#[derive(Debug, Clone)]
pub struct GlassJob {
    pub id: SurfaceId,
    pub region: GlassRegion,
    pub needs_frame: bool,
    pub generation: u64,
}

#[derive(Debug, Clone)]
pub struct GlassFrame {
    pub id: SurfaceId,
    pub region: GlassRegion,
    pub generation: u64,
    pub width: usize,
    pub height: usize,
    pub luminance: f64,
    /// Rendered output pixels (`None` means capture failed after 3 retries -> drop frame).
    pub pixels: Option<Arc<FramePixels>>,
}

#[derive(Debug)]
pub struct SampleBatchResult {
    pub epoch: u64,
    pub frames: Vec<GlassFrame>,
    pub motion: bool,
    pub rendered: bool,
}

enum WorkerCommand {
    Sample {
        epoch: u64,
        reset: bool,
        jobs: Vec<GlassJob>,
    },
    Seed(SurfaceId, PixelRect, Vec<u32>, std::time::Instant),
    Reclaim,
    Shutdown,
}

// Transparent menu bars need contrast only. The UI samples unpainted
// pixels from the strip, so they do not require a Magnifier device.
fn menu_strip(job: &GlassJob) -> bool {
    job.id < 1000 && job.id % 10 == 3 && job.region.material == idock_core::preferences::Finish::Clear
}

struct Group {
    first: usize,
    second: Option<usize>,
    bounds: PixelRect,
}

// Only combine adjacent strips. A native Magnifier owns a D3D9 device;
// changing its source between distant rectangles can return the prior image.
fn groups_for(jobs: &[GlassJob], filtered: bool) -> Vec<Group> {
    let mut groups = Vec::<Group>::with_capacity(jobs.len());
    for (i, job) in jobs.iter().enumerate() {
        let r = job.region.capture();
        if filtered && job.id < 1000 {
            let mut paired = false;
            for group in &mut groups {
                let a = jobs[group.first].id;
                let b = job.id;
                if group.second.is_some() || a >= 1000 || !(a / 10 == b / 10 && a % 10 == 1 && b % 10 == 2) {
                    continue;
                }
                if let Some(union) = adjacent(group.bounds, r) {
                    group.second = Some(i);
                    group.bounds = union;
                    paired = true;
                    break;
                }
            }
            if paired { continue; }
        }
        groups.push(Group { first: i, second: None, bounds: r });
    }
    groups
}

fn adjacent(a: PixelRect, b: PixelRect) -> Option<PixelRect> {
    let u = PixelRect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom));
    let area = |r: PixelRect| i64::from(r.width()) * i64::from(r.height());
    (a.width() > 0 && b.width() > 0 && a.height() > 0 && b.height() > 0
        && u.width() <= 32768 && u.height() <= 32768
        && a.left.max(b.left) - a.right.min(b.right) <= 24
        && a.top.max(b.top) - a.bottom.min(b.bottom) <= 24
        && area(u) * 4 <= (area(a) + area(b)) * 5).then_some(u)
}

fn crop<'a>(src: &'a [u32], bounds: PixelRect, rect: PixelRect, scratch: &'a mut Vec<u32>) -> &'a [u32] {
    if bounds == rect { return src; }
    let stride = bounds.width() as usize;
    let start = (rect.top - bounds.top) as usize * stride + (rect.left - bounds.left) as usize;
    let width = rect.width() as usize;
    scratch.clear();
    scratch.reserve(width * rect.height() as usize);
    for y in 0..rect.height() as usize {
        let offset = start + y * stride;
        scratch.extend_from_slice(&src[offset..offset + width]);
    }
    scratch
}

#[test]
fn strip_crops_preserve_every_pixel_and_reject_distant_sources() {
    let a = PixelRect::new(-4, 0, 0, 2);
    let b = PixelRect::new(0, 0, 4, 3);
    let u = adjacent(a,b).unwrap();
    let data: Vec<_> = (0..24).collect();
    let mut scratch = vec![];
    assert_eq!(crop(&data, u, a, &mut scratch), &[0,1,2,3,8,9,10,11]);
    assert_eq!(crop(&data, u, b, &mut scratch), &[4,5,6,7,12,13,14,15,20,21,22,23]);
    assert!(adjacent(a, PixelRect::new(0, 900, 4, 903)).is_none());
}

struct Channel {
    sampler: Option<DesktopPixels>,
    fixture: Option<PixelFixture>,
    region: Option<GlassRegion>,
    lens: Option<LiveLens>,
    buffers: Option<GlassBuffers>,
    valid: bool,
    failures: u32,
    still: u8,
}

impl Channel {
    fn new(fixture: Option<PixelFixture>) -> Self {
        Self {
            sampler: if fixture.is_none() {
                Some(DesktopPixels::new())
            } else {
                None
            },
            fixture,
            region: None,
            lens: None,
            buffers: None,
            valid: false,
            failures: 0,
            still: 0,
        }
    }

    fn update(
        &mut self,
        bounds: GlassRegion,
        needs_frame: bool,
        shared_dc: Option<HDC>,
        source: Option<&[u32]>,
        filtered: bool,
    ) -> (bool, bool, Option<(f64, Arc<FramePixels>)>) {
        let capture = bounds.capture();
        let cap_len = (capture.width().max(0) as usize) * (capture.height().max(0) as usize);
        let geom = bounds.geometry_key();

        if self.region != Some(geom) {
            let out_len = (geom.box_rect.width().max(0) as usize)
                * (geom.box_rect.height().max(0) as usize);
            if cap_len == 0 || out_len == 0 || cap_len < out_len {
                return (false, false, None);
            }
            let need_realloc = self
                .buffers
                .as_ref()
                .is_none_or(|b| b.capture_count() != cap_len || b.output_count() != out_len);
            if need_realloc {
                self.buffers = None;
                self.buffers = Some(GlassBuffers::new(cap_len, out_len));
                idock_core::timing::sample_buffer(cap_len);
            }
            let only_optics = self.lens.is_some()
                && self.region.is_some_and(|prior| {
                    GlassRegion {
                        strength: geom.strength,
                        radius: geom.radius,
                        ..prior
                    } == geom
                });
            if only_optics {
                self.lens
                    .as_mut()
                    .unwrap()
                    .set_optics(geom.radius, geom.strength);
            } else {
                self.lens = Some(LiveLens::new(geom, true));
            }
            self.region = Some(geom);
            self.valid = false;
        }

        let mut rendered = false;
        let mut changed = false;
        let valid = &mut self.valid;
        let lens = self.lens.as_mut().unwrap();
        let buffers = self.buffers.as_mut().unwrap();

        let mut consume = |current: &[u32]| {
            rendered = !*valid || current != buffers.previous();
            changed = *valid && rendered;
            if !rendered {
                return;
            }
            *valid = false;
            let (previous, out_pixels) = buffers.split_mut();
            lens.render_into(current, previous, out_pixels);
            previous.copy_from_slice(current);
            *valid = true;
        };

        let ok = if let Some(ref fx) = self.fixture {
            fx(capture, &mut consume)
        } else if filtered {
            source.is_some_and(|pixels| { consume(pixels); true })
        } else if let Some(ref mut sampler) = self.sampler {
            if let Some(dc) = shared_dc {
                sampler.read_with_dc(dc, capture, consume)
            } else {
                sampler.read(capture, consume)
            }
        } else {
            false
        };

        if ok {
            self.failures = 0;
            if rendered {
                self.still = 0;
            } else if self.still < 18 {
                self.still += 1;
                if self.still == 18 {
                    buffers.idle();
                }
            }
            if rendered || needs_frame {
                let lum = self.lens.as_ref().unwrap().luminance();
                let output = buffers.frame();
                return (true, changed, Some((lum, output)));
            }
            return (false, changed, None);
        }

        if let Some(ref mut sampler) = self.sampler {
            sampler.release_gdi();
        }
        self.valid = false;
        if self.failures >= 3 {
            return (false, false, None);
        }
        self.failures += 1;
        (self.failures == 3, false, None)
    }
}

/// Dedicated background glass sampler worker matching `LiveGlass.cs` backpressure,
/// adaptive `40ms <-> 100ms` cadence, and immediate buffer disposal when panels retire.
pub struct LiveGlassWorker {
    tx: Option<mpsc::Sender<WorkerCommand>>,
    rx: mpsc::Receiver<SampleBatchResult>,
    thread: Option<JoinHandle<()>>,
    busy: bool,
    has_channels: bool,
    still_frames: u32,
    epoch: u64,
    reset_pending: bool,
    compat_pid: Arc<std::sync::atomic::AtomicU32>,
}

impl LiveGlassWorker {
    pub fn new(fixture: Option<PixelFixture>) -> Self {
        Self::with_notify(fixture, None)
    }

    /// Creates a glass worker that posts `(hwnd, msg)` immediately upon finishing
    /// each batch so the UI thread never waits for the next polling timer tick.
    pub fn with_notify(fixture: Option<PixelFixture>, notify: Option<(isize, u32)>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<WorkerCommand>();
        let (res_tx, res_rx) = mpsc::channel::<SampleBatchResult>();

        let compat_pid = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let child_pid = compat_pid.clone();
        let thread = thread::Builder::new()
            .name("iDock local glass".into())
            .spawn(move || {
                let filtered = notify.is_some() && fixture.is_none() && !crate::capture::legacy_capture();
                let mut underlay = crate::underlay::Scene::default();
                let mut compat = crate::compat::Fallback::new(child_pid);
                let mut scratch = Vec::new();
                let mut pending = None;
                let mut channels: HashMap<SurfaceId, Channel> = HashMap::new();
                loop {
                    compat.retire();
                    let cmd = if compat.active() {
                        match cmd_rx.recv_timeout(std::time::Duration::from_millis(100)) {
                            Ok(cmd) => cmd,
                            Err(mpsc::RecvTimeoutError::Timeout) => continue,
                            Err(_) => break,
                        }
                    } else if let Ok(cmd) = cmd_rx.recv() { cmd } else { break };
                    match cmd {
                        WorkerCommand::Seed(id, rect, pixels, taken) => {
                            pending = Some((id,rect,pixels,taken));
                        }
                        WorkerCommand::Reclaim => {
                            crate::filtered::release_idle_heap();
                        }
                        WorkerCommand::Shutdown => {
                            channels.clear();
                            break;
                        }
                        WorkerCommand::Sample { epoch, reset, jobs } => {
                            channels.retain(|id, _| !reset && jobs.iter().any(|job| job.id == *id));
                            let groups = groups_for(&jobs, filtered);
                            let seed = pending.take().filter(|(_,_,_,taken)| !reset && taken.elapsed().as_millis()<150);
                            compat.begin();
                            if !groups.iter().any(|g| g.second.is_some()) {
                                scratch = Vec::new();
                            }
                            let mut frames = Vec::new();
                            let mut motion = false;
                            let mut any_rendered = false;

                            // Acquire the desktop DC once per batch instead of once per channel.
                            if filtered {
                                underlay.refresh(notify.unwrap().0, &jobs);
                            }
                            let shared_dc = if fixture.is_none() && jobs.iter().any(|j| !filtered || menu_strip(j)) {
                                let dc = unsafe { GetDC(None) };
                                if dc.is_invalid() { None } else { Some(dc) }
                            } else {
                                None
                            };

                            let mut render = |job: &GlassJob, source: Option<&[u32]>| {
                                let ch = channels.entry(job.id).or_insert_with(|| Channel::new(fixture.clone()));
                                let (repaint, ch_changed, payload) =
                                    ch.update(job.region, job.needs_frame, shared_dc, source, filtered && !menu_strip(job));
                                motion |= ch_changed;
                                if repaint {
                                    any_rendered = true;
                                    let (w, h) = job.region.output_dimensions();
                                    let (lum, pixels) = match payload {
                                        Some((l, p)) => (l, Some(p)),
                                        None => (0.0, None),
                                    };
                                    frames.push(GlassFrame {
                                        id: job.id,
                                        region: job.region,
                                        generation: job.generation,
                                        width: w,
                                        height: h,
                                        luminance: lum,
                                        pixels,
                                    });
                                }
                            };
                            for group in groups {
                                let first = &jobs[group.first];
                                let mut dispatch = |src: Option<&[u32]>| {
                                    for idx in [Some(group.first), group.second].into_iter().flatten() {
                                        let job = &jobs[idx];
                                        let pixels = src.map(|p| crop(p, group.bounds, job.region.capture(), &mut scratch));
                                        render(job, pixels);
                                    }
                                };
                                if !filtered || menu_strip(first) {
                                    dispatch(None);
                                    continue;
                                }
                                if underlay.read(group.bounds, |p| dispatch(Some(p))) {
                                    continue;
                                }
                                if let Some((id,rect,pixels,_))=&seed
                                    && *id==first.id && *rect==group.bounds && first.needs_frame
                                {
                                    dispatch(Some(pixels));
                                    continue;
                                }
                                if !compat.read(notify.unwrap().0, first.id, group.bounds, |p| dispatch(Some(p))) {
                                    dispatch(None);
                                }
                            }
                            compat.finish();
                            if let Some(dc) = shared_dc {
                                unsafe {
                                    let _ = ReleaseDC(None, dc);
                                }
                            }
                            if res_tx
                                .send(SampleBatchResult {
                                    epoch,
                                    frames,
                                    motion,
                                    rendered: any_rendered,
                                })
                                .is_err()
                            {
                                break;
                            }
                            if let Some((hwnd, msg)) = notify
                                && hwnd != 0
                            {
                                unsafe {
                                    let _ = PostMessageW(
                                        Some(HWND(hwnd as *mut c_void)),
                                        msg,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }
                }
                channels.clear();
            })
            .expect("spawn glass worker");

        Self {
            tx: Some(cmd_tx),
            rx: res_rx,
            thread: Some(thread),
            busy: false,
            has_channels: false,
            still_frames: 0,
            epoch: 0,
            reset_pending: false,
            compat_pid,
        }
    }

    /// Save only the future panel footprint before it becomes visible.
    /// The glass thread performs blur and refraction; a late or resized first
    /// frame never replaces a current one. The next batch resumes live capture.
    pub fn seed_popup(&self, id: SurfaceId, r: PixelRect) {
        if self.compat_pid()!=0 || crate::capture::legacy_capture() || r.width()<=0 || r.height()<=0 {
            return;
        }
        if let Some(tx)=&self.tx {
            DesktopPixels::new().read(r, |pixels| {
                let _=tx.send(WorkerCommand::Seed(id,r,pixels.to_vec(),std::time::Instant::now()));
            });
        }
    }

    pub fn reclaim_idle_scratch(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerCommand::Reclaim);
        }
    }

    pub fn compat_pid(&self) -> u32 {
        self.compat_pid.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn recommended_interval_ms(&self) -> u64 {
        if self.still_frames >= 48 {
            250
        } else if self.still_frames >= 18 {
            100
        } else {
            40
        }
    }

    /// Snaps the sampling cadence back to active 40ms (e.g. when a window starts moving).
    pub fn wake(&mut self) {
        self.still_frames = 0;
    }

    pub fn refresh_display(&mut self) {
        self.epoch += 1;
        self.reset_pending = true;
    }

    pub fn submit(&mut self, jobs: Vec<GlassJob>) -> bool {
        // The first empty batch retires the previous channels. Later empty
        // ticks have no visual work and need no worker or window notification.
        if self.busy || (jobs.is_empty() && !self.has_channels) {
            return false;
        }
        let Some(ref tx) = self.tx else {
            return false;
        };
        let reset = self.reset_pending;
        self.has_channels = !jobs.is_empty();
        if !self.has_channels { self.still_frames = 48; }
        self.reset_pending = false;
        self.busy = true;
        if tx
            .send(WorkerCommand::Sample {
                epoch: self.epoch,
                reset,
                jobs,
            })
            .is_err()
        {
            self.busy = false;
            return false;
        }
        true
    }

    pub fn try_poll(&mut self) -> Option<SampleBatchResult> {
        match self.rx.try_recv() {
            Ok(batch) => {
                self.busy = false;
                if batch.epoch != self.epoch {
                    return None;
                }
                self.still_frames = if batch.rendered {
                    0
                } else {
                    self.still_frames.saturating_add(1)
                };
                Some(batch)
            }
            Err(_) => None,
        }
    }

    pub fn wait_result(&mut self) -> Option<SampleBatchResult> {
        if !self.busy {
            return None;
        }
        match self.rx.recv() {
            Ok(batch) => {
                self.busy = false;
                if batch.epoch != self.epoch {
                    return None;
                }
                self.still_frames = if batch.rendered {
                    0
                } else {
                    self.still_frames.saturating_add(1)
                };
                Some(batch)
            }
            Err(_) => {
                self.busy = false;
                None
            }
        }
    }
}

impl Drop for LiveGlassWorker {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(WorkerCommand::Shutdown);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffers::bytes_in_use;
    use crate::lens::GlassInsets;
    use idock_core::preferences::Finish;

    #[test]
    fn worker_renders_skips_unchanged_and_releases_buffers_on_retire() {
        let _guard = crate::buffers::BUFFER_TEST_LOCK.lock().unwrap();
        let base_bytes = bytes_in_use();
        let fixture: PixelFixture = Arc::new(|rect, consume| {
            let data = vec![0x0040_80C0u32; (rect.width() * rect.height()) as usize];
            consume(&data);
            true
        });
        let mut worker = LiveGlassWorker::new(Some(fixture));
        let job = GlassJob {
            id: 1,
            region: GlassRegion {
                box_rect: PixelRect::new(0, 0, 120, 40),
                side: false,
                radius: 16,
                blur: 4,
                strength: 50.0,
                material: Finish::Liquid,
                scale: 1.0,
                insets: GlassInsets::default(),
            },
            needs_frame: true,
            generation: 1,
        };

        let mut next = job.clone();
        next.region.box_rect = PixelRect::new(124, 0, 164, 40);
        next.id = 2;
        assert_eq!(groups_for(&[job.clone(), next.clone()], true).len(), 1);
        assert_eq!(groups_for(&[job.clone(), next.clone()], false).len(), 2);
        next.id = 12;
        assert_eq!(groups_for(&[job.clone(), next.clone()], true).len(), 2);
        next.id = 1001;
        assert_eq!(groups_for(&[job.clone(), next], true).len(), 2);

        assert!(worker.submit(vec![job.clone()]));
        let res1 = worker.wait_result().unwrap();
        assert_eq!(res1.frames.len(), 1);
        assert!(res1.rendered);
        assert!(bytes_in_use() > base_bytes);

        assert!(worker.submit(vec![job.clone()]));
        let repeated = worker.wait_result().unwrap();
        assert!(Arc::ptr_eq(res1.frames[0].pixels.as_ref().unwrap(), repeated.frames[0].pixels.as_ref().unwrap()));
        drop(repeated);
        drop(res1);

        // Identical frame with needs_frame=false skips repaint
        let mut job2 = job.clone();
        job2.needs_frame = false;
        assert!(worker.submit(vec![job2]));
        let res2 = worker.wait_result().unwrap();
        assert!(res2.frames.is_empty());
        assert!(!res2.rendered);

        // Retiring the panel releases buffers immediately!
        assert!(worker.submit(vec![]));
        let _ = worker.wait_result().unwrap();
        assert_eq!(bytes_in_use(), base_bytes);
        assert!(!worker.submit(vec![]), "idle worker must not post empty batches");
        assert!(worker.submit(vec![job]));
        assert!(worker.wait_result().unwrap().rendered);
    }
}
