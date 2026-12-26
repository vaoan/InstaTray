//! Which rows are selected: by id, so a selection survives reloads and new orders (JobRows.java kept Job objects).
//! Click = only that row, ⌘/Ctrl-click = add or take out, Shift-click = the range from the last click.

#[derive(Default, Debug)]
pub struct Selection {
    ids: Vec<u64>,
    anchor: Option<u64>,
}

impl Selection {
    pub fn contains(&self, id: u64) -> bool {
        self.ids.contains(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// The selected rows in the list's order.
    pub fn in_order(&self, shown: &[u64]) -> Vec<u64> {
        shown.iter().copied().filter(|id| self.ids.contains(id)).collect()
    }

    /// The first selected row in the list's order (what Detalles and Enter act on).
    pub fn first(&self, shown: &[u64]) -> Option<u64> {
        shown.iter().copied().find(|id| self.ids.contains(id))
    }

    /// A press on the row at `index` of `shown`.
    pub fn press(&mut self, shown: &[u64], index: usize, shift: bool, toggle: bool) {
        let Some(&id) = shown.get(index) else { return };
        if shift {
            let from = self.anchor.and_then(|a| shown.iter().position(|&x| x == a)).unwrap_or(index);
            let (a, b) = (from.min(index), from.max(index));
            if !toggle {
                self.ids.clear();
            }
            for &x in &shown[a..=b] {
                if !self.ids.contains(&x) {
                    self.ids.push(x);
                }
            }
            return;
        }
        if toggle {
            if let Some(p) = self.ids.iter().position(|&x| x == id) {
                self.ids.remove(p);
            } else {
                self.ids.push(id);
            }
        } else {
            self.ids = vec![id];
        }
        self.anchor = Some(id);
    }

    /// Only this row (a right click on a row that wasn't selected).
    pub fn only(&mut self, id: u64) {
        self.ids = vec![id];
        self.anchor = Some(id);
    }

    /// Arrow keys: the row before / after the first selected one; the index it moved to.
    pub fn step(&mut self, shown: &[u64], delta: i32) -> Option<usize> {
        if shown.is_empty() {
            return None;
        }
        let at = match self.first(shown).and_then(|id| shown.iter().position(|&x| x == id)) {
            Some(i) => (i as i32 + delta).clamp(0, shown.len() as i32 - 1) as usize,
            None => 0,
        };
        self.only(shown[at]);
        Some(at)
    }

    /// After a reload: rows no longer listed drop out.
    pub fn retain(&mut self, shown: &[u64]) {
        self.ids.retain(|id| shown.contains(id));
        if self.anchor.is_some_and(|a| !shown.contains(&a)) {
            self.anchor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_reloads_and_drops_what_is_filtered_out() {
        // DownloadsWindowTest: the selected row finishes and moves after the queued one, still selected
        let mut s = Selection::default();
        s.press(&[1, 2], 0, false, false);
        s.retain(&[2, 1]);
        assert_eq!(s.first(&[2, 1]), Some(1));
        // it leaves the "Descargando" filter: nothing stays selected
        s.press(&[3, 4], 0, false, false);
        s.retain(&[4]);
        assert!(s.is_empty());
    }

    #[test]
    fn clicks_and_keys() {
        let shown = [10, 11, 12, 13];
        let mut s = Selection::default();
        s.press(&shown, 1, false, false);
        s.press(&shown, 3, true, false);
        assert_eq!(s.in_order(&shown), [11, 12, 13]);
        s.press(&shown, 2, false, true);
        assert_eq!(s.in_order(&shown), [11, 13]);
        s.press(&shown, 0, false, true);
        assert_eq!(s.in_order(&shown), [10, 11, 13]);
        assert_eq!(s.step(&shown, 1), Some(1));
        assert_eq!(s.in_order(&shown), [11]);
        assert_eq!(s.step(&shown, -5), Some(0));
        assert!(s.contains(10));
        s.only(12);
        assert_eq!(s.in_order(&shown), [12]);
    }
}
