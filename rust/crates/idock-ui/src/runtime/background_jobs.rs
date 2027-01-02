//! One pending batch per operation. Only the queue is locked, never Shell or COM.
use super::BgCmd;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

#[derive(Default)]
pub(super) struct Jobs {
    pending: Mutex<VecDeque<BgCmd>>,
    ready: Condvar,
}

impl Jobs {
    pub(super) fn send(&self, cmd: BgCmd) {
        let mut q = self.pending.lock().unwrap();
        if matches!(cmd, BgCmd::Shutdown) {
            q.clear();
        } else if let Some(old) = q
            .iter_mut()
            .find(|c| std::mem::discriminant(*c) == std::mem::discriminant(&cmd))
        {
            match (old, cmd) {
                (BgCmd::LoadIcons(batch), BgCmd::LoadIcons(next)) => batch.extend(next),
                (BgCmd::CaptureStagePreviews(batch), BgCmd::CaptureStagePreviews(next)) => {
                    batch.extend(next)
                }
                (BgCmd::ScanWifi(force), BgCmd::ScanWifi(next)) => *force |= next,
                (BgCmd::LoadCatalogIcons(epoch, batch), BgCmd::LoadCatalogIcons(next, paths)) => {
                    if !epoch.ptr_eq(&next) {
                        *epoch = next;
                        batch.clear();
                    }
                    batch.extend(paths);
                }
                (slot, latest) => *slot = latest,
            }
            return;
        }
        q.push_back(cmd);
        self.ready.notify_one();
    }

    pub(super) fn recv(&self) -> BgCmd {
        let q = self.pending.lock().unwrap();
        self.ready
            .wait_while(q, |q| q.is_empty())
            .unwrap()
            .pop_front()
            .unwrap()
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.pending.lock().unwrap().len()
    }
}

#[test]
fn bursts_merge_without_losing_forced_scans_or_pending_identities() {
    let q = Jobs::default();
    q.send(BgCmd::ScanWifi(true));
    for i in 0..100 {
        q.send(BgCmd::ScanWifi(false));
        q.send(BgCmd::ReadAudio);
        q.send(BgCmd::CaptureStagePreviews(vec![(i, 1, 1)]));
    }
    assert_eq!(q.len(), 3);
    assert!(matches!(q.recv(), BgCmd::ScanWifi(true)));
    assert!(matches!(q.recv(), BgCmd::ReadAudio));
    assert!(matches!(q.recv(),BgCmd::CaptureStagePreviews(batch) if batch.len()==100));
    q.send(BgCmd::ScanApps);
    q.send(BgCmd::Shutdown);
    assert!(matches!(q.recv(), BgCmd::Shutdown));
    assert_eq!(q.len(), 0);
}

#[test]
fn closing_catalog_cancels_old_pixels_but_preserves_new_page_requests() {
    let q = Jobs::default();
    for prefix in ["old", "current"] {
        let epoch = std::sync::Arc::new(());
        for page in 0..2 {
            q.send(BgCmd::LoadCatalogIcons(
                std::sync::Arc::downgrade(&epoch),
                vec![format!("{prefix}{page}")],
            ));
        }
    }
    assert_eq!(q.len(), 1);
    assert!(matches!(q.recv(),BgCmd::LoadCatalogIcons(_,batch) if batch==["current0","current1"]));
}
