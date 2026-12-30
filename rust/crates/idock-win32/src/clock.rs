use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::SystemInformation::GetTickCount64;

pub fn qpc_frequency() -> i64 {
    let mut freq = 0i64;
    unsafe {
        let _ = QueryPerformanceFrequency(&mut freq);
    }
    freq.max(1)
}

pub fn qpc_now() -> i64 {
    let mut now = 0i64;
    unsafe {
        let _ = QueryPerformanceCounter(&mut now);
    }
    now
}

pub fn tick_ms() -> i64 {
    unsafe { GetTickCount64() as i64 }
}

pub fn enable_timing() {
    idock_core::timing::enable_with_clock(qpc_now, qpc_frequency());
}

pub fn mark(phase: &str, value: i64) {
    idock_core::timing::mark_at(qpc_now(), phase, value);
}

pub fn close_timing() {
    idock_core::timing::close_at(qpc_now());
}
