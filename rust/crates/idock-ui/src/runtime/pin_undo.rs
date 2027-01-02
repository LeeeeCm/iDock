use super::SavedPin;

#[derive(Default)]
pub(super) struct PinUndo {
    removed: Option<(SavedPin, usize, i64)>,
}

impl PinUndo {
    pub(super) fn remove(&mut self, pins: &mut Vec<SavedPin>, index: usize, now: i64) {
        self.removed = Some((pins.remove(index), index, now + 6000));
    }

    pub(super) fn available(&mut self, now: i64) -> bool {
        if self
            .removed
            .as_ref()
            .is_some_and(|(_, _, until)| now >= *until)
        {
            self.removed = None;
        }
        self.removed.is_some()
    }

    pub(super) fn restore(&mut self, pins: &mut Vec<SavedPin>, now: i64) -> bool {
        let Some((pin, index, until)) = self.removed.take() else {
            return false;
        };
        if now >= until || pins.iter().any(|p| p.id.eq_ignore_ascii_case(&pin.id)) {
            return false;
        }
        pins.insert(index.min(pins.len()), pin);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(id: &str) -> SavedPin {
        SavedPin {
            id: id.into(),
            path: Some(format!("{id}.lnk")),
            linked_app: Some("example.exe".into()),
            folder: false,
            separate: true,
            package_id: Some("package".into()),
        }
    }

    #[test]
    fn only_latest_removal_can_be_restored_once() {
        let mut pins = vec![pin("a"), pin("b"), pin("c")];
        let mut undo = PinUndo::default();
        undo.remove(&mut pins, 0, 100);
        undo.remove(&mut pins, 0, 200);
        assert!(undo.restore(&mut pins, 6199));
        assert_eq!(pins, [pin("b"), pin("c")]);
        assert!(!undo.restore(&mut pins, 6199));
    }

    #[test]
    fn expired_and_repinned_entries_are_not_inserted() {
        let mut pins = vec![pin("a"), pin("b")];
        let mut undo = PinUndo::default();
        undo.remove(&mut pins, 1, 100);
        assert!(!undo.restore(&mut pins, 6100));
        undo.remove(&mut pins, 0, 7000);
        pins.push(pin("A"));
        assert!(!undo.restore(&mut pins, 7001));
        assert_eq!(pins, [pin("A")]);
    }
}
