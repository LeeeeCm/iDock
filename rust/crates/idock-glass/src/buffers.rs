use std::sync::atomic::{AtomicI64, Ordering};

static BYTES_IN_USE: AtomicI64 = AtomicI64::new(0);

// Both allocation tests assert exact deltas on the same process-wide counter.
#[cfg(test)]
pub(crate) static BUFFER_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Returns total pixel buffer bytes currently allocated across all live glass channels.
/// Must return to 0 once all panels unwatch / close.
pub fn bytes_in_use() -> i64 {
    BYTES_IN_USE.load(Ordering::Relaxed)
}

/// One contiguous pixel allocation split into `previous` (also used as blur scratch)
/// and `pixels` (rendered output), matching `GlassBuffers.cs`.
/// Immediately freed on `Drop` with zero GC retention.
pub struct GlassBuffers {
    storage: Vec<u32>,
    split: usize,
}

impl GlassBuffers {
    pub fn new(capture_count: usize, output_count: usize) -> Self {
        assert!(capture_count >= output_count && output_count > 0);
        let total = capture_count
            .checked_add(output_count)
            .expect("glass buffer count overflow");
        let bytes = total
            .checked_mul(std::mem::size_of::<u32>())
            .expect("glass buffer byte overflow") as i64;
        let storage = vec![0u32; total];
        BYTES_IN_USE.fetch_add(bytes, Ordering::Relaxed);
        Self {
            storage,
            split: capture_count,
        }
    }

    pub fn capture_count(&self) -> usize {
        self.split
    }

    pub fn output_count(&self) -> usize {
        self.storage.len() - self.split
    }

    pub fn split_mut(&mut self) -> (&mut [u32], &mut [u32]) {
        self.storage.split_at_mut(self.split)
    }

    pub fn previous(&self) -> &[u32] {
        &self.storage[..self.split]
    }

    pub fn pixels(&self) -> &[u32] {
        &self.storage[self.split..]
    }
}

impl Drop for GlassBuffers {
    fn drop(&mut self) {
        let bytes = (self.storage.len() * std::mem::size_of::<u32>()) as i64;
        BYTES_IN_USE.fetch_sub(bytes, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_bytes_return_to_zero_on_drop() {
        let _guard = BUFFER_TEST_LOCK.lock().unwrap();
        let base = bytes_in_use();
        {
            let mut buf = GlassBuffers::new(1000, 800);
            assert_eq!(buf.capture_count(), 1000);
            assert_eq!(buf.output_count(), 800);
            assert_eq!(bytes_in_use(), base + 1800 * 4);
            let (prev, out) = buf.split_mut();
            prev[0] = 0x11223344;
            out[0] = 0xAABBCCDD;
        }
        assert_eq!(bytes_in_use(), base);
    }
}
