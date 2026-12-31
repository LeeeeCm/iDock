use idock_core::layout::PixelRect;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, HDC, ReleaseDC};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::buffers::GlassBuffers;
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
    pub pixels: Option<Vec<u32>>,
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
    Shutdown,
}

struct Channel {
    sampler: Option<DesktopPixels>,
    fixture: Option<PixelFixture>,
    region: Option<GlassRegion>,
    lens: Option<LiveLens>,
    buffers: Option<GlassBuffers>,
    valid: bool,
    failures: u32,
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
        }
    }

    fn update(
        &mut self,
        bounds: GlassRegion,
        needs_frame: bool,
        shared_dc: Option<HDC>,
    ) -> (bool, bool, Option<(f64, Vec<u32>)>) {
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
            let (previous, out_pixels) = buffers.split_mut();
            rendered = !*valid || current != previous;
            changed = *valid && rendered;
            if !rendered {
                return;
            }
            *valid = false;
            lens.render_into(current, previous, out_pixels);
            previous.copy_from_slice(current);
            *valid = true;
        };

        let ok = if let Some(ref fx) = self.fixture {
            fx(capture, &mut consume)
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
            if rendered || needs_frame {
                let lum = self.lens.as_ref().unwrap().luminance();
                let copy = self.buffers.as_ref().unwrap().pixels().to_vec();
                return (true, changed, Some((lum, copy)));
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
    still_frames: u32,
    epoch: u64,
    reset_pending: bool,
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

        let thread = thread::Builder::new()
            .name("iDock local glass".into())
            .spawn(move || {
                let mut channels: HashMap<SurfaceId, Channel> = HashMap::new();
                while let Ok(cmd) = cmd_rx.recv() {
                    match cmd {
                        WorkerCommand::Shutdown => {
                            channels.clear();
                            break;
                        }
                        WorkerCommand::Sample { epoch, reset, jobs } => {
                            if reset {
                                channels.clear();
                            }
                            channels.retain(|id, _| jobs.iter().any(|j| j.id == *id));

                            let mut frames = Vec::new();
                            let mut motion = false;
                            let mut any_rendered = false;

                            // Acquire the desktop DC once per batch instead of once per channel.
                            let shared_dc = if fixture.is_none() && !jobs.is_empty() {
                                let dc = unsafe { GetDC(None) };
                                if dc.is_invalid() { None } else { Some(dc) }
                            } else {
                                None
                            };

                            for job in jobs {
                                let ch = channels
                                    .entry(job.id)
                                    .or_insert_with(|| Channel::new(fixture.clone()));
                                let (repaint, ch_changed, payload) =
                                    ch.update(job.region, job.needs_frame, shared_dc);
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
                            }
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
            still_frames: 0,
            epoch: 0,
            reset_pending: false,
        }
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
        if self.busy {
            return false;
        }
        let Some(ref tx) = self.tx else {
            return false;
        };
        let reset = self.reset_pending;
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

        assert!(worker.submit(vec![job.clone()]));
        let res1 = worker.wait_result().unwrap();
        assert_eq!(res1.frames.len(), 1);
        assert!(res1.rendered);
        assert!(bytes_in_use() > base_bytes);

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
    }
}
