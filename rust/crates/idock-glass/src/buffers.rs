use std::sync::Arc;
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

#[derive(Debug)]
pub struct FramePixels(Vec<u32>);

impl From<Vec<u32>> for FramePixels {
    fn from(data: Vec<u32>) -> Self {
        BYTES_IN_USE.fetch_add((data.capacity() * 4) as i64, Ordering::Relaxed);
        Self(data)
    }
}

impl std::ops::Deref for FramePixels {
    type Target = [u32];
    fn deref(&self) -> &[u32] {
        &self.0
    }
}

impl Drop for FramePixels {
    fn drop(&mut self) {
        BYTES_IN_USE.fetch_sub((self.0.capacity() * 4) as i64, Ordering::Relaxed);
    }
}

pub struct GlassBuffers {
    previous: FramePixels,
    output: Arc<FramePixels>,
    spare: Option<Arc<FramePixels>>,
}

impl GlassBuffers {
    pub fn new(capture_count: usize, output_count: usize) -> Self {
        assert!(capture_count >= output_count && output_count > 0);
        Self {
            previous: vec![0; capture_count].into(),
            output: Arc::new(vec![0; output_count].into()),
            spare: None,
        }
    }

    pub fn capture_count(&self) -> usize {
        self.previous.len()
    }

    pub fn output_count(&self) -> usize {
        self.output.len()
    }

    pub fn split_mut(&mut self) -> (&mut [u32], &mut [u32]) {
        // The UI can still own the last frame during a repaint or a transition.
        if Arc::get_mut(&mut self.output).is_none() {
            let next = self
                .spare
                .take()
                .filter(|frame| Arc::strong_count(frame) == 1 && Arc::weak_count(frame) == 0)
                .unwrap_or_else(|| Arc::new(vec![0; self.output.len()].into()));
            self.spare = Some(std::mem::replace(&mut self.output, next));
        }
        (
            &mut self.previous.0,
            &mut Arc::get_mut(&mut self.output).unwrap().0,
        )
    }

    pub fn previous(&self) -> &[u32] {
        &self.previous
    }

    pub fn pixels(&self) -> &[u32] {
        &self.output
    }

    pub(crate) fn frame(&self) -> Arc<FramePixels> {
        self.output.clone()
    }

    pub(crate) fn idle(&mut self) {
        self.spare = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_output_is_immutable_and_reused_after_release() {
        let _guard = BUFFER_TEST_LOCK.lock().unwrap();
        let base = bytes_in_use();
        let mut buf = GlassBuffers::new(16, 8);
        buf.split_mut().1.fill(17);
        let first = buf.frame();
        let ptr = first.as_ptr();
        buf.split_mut().1.fill(42);
        let second = buf.frame();
        assert_eq!(&first[..], &[17; 8]);
        drop(first);
        buf.split_mut().1.fill(33);
        assert_eq!(buf.pixels().as_ptr(), ptr);
        assert_eq!(&second[..], &[42; 8]);
        drop(second);
        buf.idle();
        assert_eq!(bytes_in_use(), base + 24 * 4);
        drop(buf);
        assert_eq!(bytes_in_use(), base);
    }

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
