//! Short-lived fallback for desktop areas covered by an unredirected window.
//! The driver retains device allocations across MagUninitialize on this system.
//! One local helper owns the devices for an entire interaction, exits on EOF,
//! and returns only the exact requested BGRA rectangle over inherited pipes.
use crate::filtered::{self, Desktop, Region};
use idock_core::layout::PixelRect;
use std::{
    io::{self, Read, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const IDLE: Duration = Duration::from_millis(280);
const READY: u8 = 0xfd;
const LIMIT: usize = 16 * 1024 * 1024;
fn pixels(rect: PixelRect) -> Option<usize> {
    let w = rect.right.checked_sub(rect.left)?;
    let h = rect.bottom.checked_sub(rect.top)?;
    if !(1..=32768).contains(&w) || !(1..=32768).contains(&h) {
        return None;
    }
    let n = w as usize * h as usize;
    (n <= LIMIT).then_some(n)
}
fn bytes(p: &[u32]) -> &[u8] {
    // Windows targets are little endian. The slice lives through write_all only.
    unsafe { std::slice::from_raw_parts(p.as_ptr().cast(), std::mem::size_of_val(p)) }
}

pub fn serve() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut owner = [0; std::mem::size_of::<isize>()];
    input.read_exact(&mut owner)?;
    drop(input);
    let Some(mut desktop) = Desktop::new(isize::from_le_bytes(owner)) else {
        return Err(io::ErrorKind::NotFound.into());
    };
    let mut out = io::stdout().lock();
    out.write_all(&[READY])?;
    out.flush()?;
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut block = [0u8; 24];
        while input.read_exact(&mut block).is_ok() && tx.send(block).is_ok() {}
    });
    let mut regions: Vec<(i32, Region)> = Vec::new();
    let mut idle = Instant::now();
    let mut maximum = 0;
    loop {
        filtered::pump();
        let buf = match rx.recv_timeout(Duration::from_millis(80)) {
            Ok(b) => b,
            Err(mpsc::RecvTimeoutError::Timeout) if idle.elapsed() < Duration::from_secs(5) => {
                continue;
            }
            Err(_) => break,
        };
        idle = Instant::now();
        let field = |n: usize| i32::from_le_bytes(buf[4 * n..4 * n + 4].try_into().unwrap());
        let slot = field(0);
        let id = field(1);
        let r = PixelRect::new(field(2), field(3), field(4), field(5));
        if slot == -1 && (0..=64).contains(&id) {
            for (old, region) in regions.iter_mut().skip(id as usize) {
                if *old != -1 {
                    region.park();
                    *old = -1;
                }
            }
            filtered::release_oversized(if id == 0 { 0 } else { maximum });
            continue;
        }
        if !(0..64).contains(&slot) || pixels(r).is_none() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if slot == 0 {
            desktop.refresh();
            maximum = 0;
        }
        maximum = maximum.max(pixels(r).unwrap());
        let slot = slot as usize;
        if slot == regions.len() {
            regions.push((id, Region::default()));
        }
        let Some((old, region)) = regions.get_mut(slot) else {
            break;
        };
        if *old != id {
            region.park();
            *old = id;
        }
        let mut status = Ok(());
        let ok = region.read(&desktop, r, |p| {
            status = out.write_all(&[1]).and_then(|_| out.write_all(bytes(p)));
        });
        status?;
        if !ok {
            out.write_all(&[0])?;
        }
        out.flush()?;
    }
    Ok(())
}

pub(super) struct Fallback {
    child: Option<Child>,
    pid: Arc<AtomicU32>,
    frame: Vec<u32>,
    last: Instant,
    slot: i32,
    previous: i32,
}
impl Fallback {
    pub fn new(pid: Arc<AtomicU32>) -> Self {
        Self {
            child: None,
            pid,
            frame: Vec::new(),
            last: Instant::now(),
            slot: 0,
            previous: 0,
        }
    }
    pub fn begin(&mut self) {
        self.slot = 0;
    }
    pub fn finish(&mut self) {
        if self.slot < self.previous
            && let Some(child) = &mut self.child
        {
            let mut end = [0u8; 24];
            end[..4].copy_from_slice(&(-1i32).to_le_bytes());
            end[4..8].copy_from_slice(&self.slot.to_le_bytes());
            let _ = child.stdin.as_mut().unwrap().write_all(&end);
            self.frame = Vec::new();
            filtered::release_idle_heap();
        }
        self.previous = self.slot;
    }
    pub fn active(&self) -> bool {
        self.child.is_some()
    }
    pub fn retire(&mut self) {
        if self.child.is_some() && self.last.elapsed() >= IDLE {
            self.close();
        }
    }
    fn close(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            drop(child.stdout.take());
            let _ = child.wait();
            self.pid.store(0, Ordering::Release);
            self.frame = Vec::new();
            filtered::release_idle_heap();
        }
    }
    fn request(&mut self, owner: isize, id: u64, r: PixelRect) -> io::Result<bool> {
        let n = pixels(r).ok_or(io::ErrorKind::InvalidInput)?;
        if self.child.is_none() {
            let exe = std::env::current_exe()?;
            let mut cmd = Command::new(&exe);
            if exe
                .file_stem()
                .is_some_and(|s| s.to_string_lossy().starts_with("idock_ui-"))
            {
                cmd.args([
                    "--ignored",
                    "--exact",
                    "compat_capture_child",
                    "--nocapture",
                ]);
            } else {
                cmd.arg("--glass-compat");
            }
            let child = cmd
                .creation_flags(0x08000000)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            self.pid.store(child.id(), Ordering::Release);
            self.child = Some(child);
            self.slot = 0;
            let child = self.child.as_mut().unwrap();
            child
                .stdin
                .as_mut()
                .unwrap()
                .write_all(&owner.to_le_bytes())?;
            let mut ready = [0];
            for _ in 0..512 {
                child.stdout.as_mut().unwrap().read_exact(&mut ready)?;
                if ready[0] == READY {
                    break;
                }
            }
            if ready[0] != READY {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        let child = self.child.as_mut().unwrap();
        let fields = [self.slot, id as i32, r.left, r.top, r.right, r.bottom];
        let mut header = [0u8; 24];
        for (dest, value) in header.chunks_exact_mut(4).zip(fields) {
            dest.copy_from_slice(&value.to_le_bytes());
        }
        child.stdin.as_mut().unwrap().write_all(&header)?;
        self.slot += 1;
        let out = child.stdout.as_mut().unwrap();
        let mut status = [0];
        out.read_exact(&mut status)?;
        if status[0] != 1 {
            return Ok(false);
        }
        self.frame.resize(n, 0);
        let data =
            unsafe { std::slice::from_raw_parts_mut(self.frame.as_mut_ptr().cast::<u8>(), n * 4) };
        out.read_exact(data)?;
        self.last = Instant::now();
        Ok(true)
    }
    pub fn read(
        &mut self,
        owner: isize,
        id: u64,
        r: PixelRect,
        mut consume: impl FnMut(&[u32]),
    ) -> bool {
        match self.request(owner, id, r) {
            Ok(true) => {
                consume(&self.frame);
                true
            }
            Ok(false) => false,
            Err(_) => {
                self.close();
                false
            }
        }
    }
}
impl Drop for Fallback {
    fn drop(&mut self) {
        self.close();
    }
}

#[test]
fn accepts_only_bounded_readbacks() {
    assert_eq!(pixels(PixelRect::new(-100, 10, 100, 30)), Some(4000));
    assert_eq!(pixels(PixelRect::new(i32::MIN, 10, i32::MAX, 30)), None);
    assert_eq!(pixels(PixelRect::new(0, 0, 32768, 32768)), None);
}
