use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

struct TimingState {
    writer: Mutex<Option<BufWriter<File>>>,
    buffers: AtomicI64,
    pixels: AtomicI64,
}

static STATE: OnceLock<TimingState> = OnceLock::new();

fn state() -> &'static TimingState {
    STATE.get_or_init(|| TimingState {
        writer: Mutex::new(None),
        buffers: AtomicI64::new(0),
        pixels: AtomicI64::new(0),
    })
}

pub fn enable_with_clock(timestamp_fn: fn() -> i64, frequency: i64) {
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let path = dir.join(format!("timing-{}.log", std::process::id()));
    if let Ok(file) = File::create(path) {
        let mut guard = state().writer.lock().unwrap();
        *guard = Some(BufWriter::new(file));
        drop(guard);
        mark_at(timestamp_fn(), "frequency", frequency);
    }
}

pub fn sample_buffer(count: usize) {
    let s = state();
    if s.writer.lock().unwrap().is_none() {
        return;
    }
    s.buffers.fetch_add(1, Ordering::Relaxed);
    s.pixels.fetch_add(count as i64, Ordering::Relaxed);
}

pub fn mark_at(timestamp: i64, phase: &str, value: i64) {
    let mut guard = state().writer.lock().unwrap();
    if let Some(ref mut w) = *guard {
        if writeln!(w, "{timestamp} {phase} {value}").is_err() || w.flush().is_err() {
            *guard = None;
        }
    }
}

pub fn close_at(timestamp: i64) {
    let s = state();
    let has_log = s.writer.lock().unwrap().is_some();
    if !has_log {
        return;
    }
    mark_at(timestamp, "sample-buffers", s.buffers.load(Ordering::Relaxed));
    mark_at(timestamp, "sample-pixels", s.pixels.load(Ordering::Relaxed));
    mark_at(timestamp, "managed-allocated", 0);
    mark_at(timestamp, "exit", 0);
    *s.writer.lock().unwrap() = None;
}
