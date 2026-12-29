//! Which rows are selected: by id, so a selection survives reloads and new orders.
//! Click = only that row, ⌘/Ctrl-click = add or take out, Shift-click = the range from the last click.
//! Keys, as in a system list: ↑ / ↓ / Home / End move the selection; with Shift they extend it from the anchor to the
//! row they move to (the "lead"); ⌘/Ctrl-A selects every shown row.

#[derive(Default, Debug)]
pub struct Selection {
    ids: Vec<u64>,
    anchor: Option<u64>,
    /// Where the keyboard is: the row the last click or arrow went to.
    lead: Option<u64>,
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

    /// Where the first selected row is in `shown` (the row the keyboard's menu opens on).
    pub fn first_index(&self, shown: &[u64]) -> Option<usize> {
        shown.iter().position(|id| self.ids.contains(id))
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
            self.lead = Some(id);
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
        self.lead = Some(id);
    }

    /// Only this row (a right click on a row that wasn't selected).
    pub fn only(&mut self, id: u64) {
        self.ids = vec![id];
        self.anchor = Some(id);
        self.lead = Some(id);
    }

    /// Arrow keys: `delta` rows from the lead (the first selected row if the lead is gone), stopping at the ends.
    /// Alone: only that row. extend (Shift): the range from the anchor to it. The index it moved to.
    pub fn step(&mut self, shown: &[u64], delta: i32, extend: bool) -> Option<usize> {
        if shown.is_empty() {
            return None;
        }
        let pos = |id: Option<u64>| id.and_then(|id| shown.iter().position(|&x| x == id));
        let from = pos(self.lead.filter(|l| self.ids.contains(l))).or_else(|| pos(self.first(shown)));
        let at = match from {
            Some(i) => (i as i64 + i64::from(delta)).clamp(0, shown.len() as i64 - 1) as usize,
            None if delta < 0 => shown.len() - 1,
            None => 0,
        };
        Some(self.go_to(shown, at, extend))
    }

    /// Home / End (`end`): the first or the last row, as `step` moves.
    pub fn jump(&mut self, shown: &[u64], end: bool, extend: bool) -> Option<usize> {
        let last = shown.len().checked_sub(1)?;
        Some(self.go_to(shown, if end { last } else { 0 }, extend))
    }

    /// Moves to row `at`: alone, or (extend) the range from the anchor to it. `at`.
    fn go_to(&mut self, shown: &[u64], at: usize, extend: bool) -> usize {
        if extend && self.anchor.is_some_and(|a| shown.contains(&a)) {
            self.press(shown, at, true, false);
        } else {
            self.only(shown[at]);
        }
        at
    }

    /// ⌘/Ctrl-A: every shown row (the anchor and lead stay).
    pub fn all(&mut self, shown: &[u64]) {
        self.ids = shown.to_vec();
    }

    /// After a reload: rows no longer listed drop out.
    pub fn retain(&mut self, shown: &[u64]) {
        self.ids.retain(|id| shown.contains(id));
        if self.anchor.is_some_and(|a| !shown.contains(&a)) {
            self.anchor = None;
        }
        if self.lead.is_some_and(|a| !shown.contains(&a)) {
            self.lead = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_reloads_and_drops_what_is_filtered_out() {
        // the selected row finishes and moves after the queued one, still selected
        let mut s = Selection::default();
        s.press(&[1, 2], 0, false, false);
        s.retain(&[2, 1]);
        assert_eq!(s.first(&[2, 1]), Some(1));
        assert_eq!(s.first_index(&[2, 1]), Some(1), "where the menu key opens the menu");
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
        // the lead is the last clicked row (10): ↓ goes to 11
        assert_eq!(s.step(&shown, 1, false), Some(1));
        assert_eq!(s.in_order(&shown), [11]);
        assert_eq!(s.step(&shown, -5, false), Some(0));
        assert!(s.contains(10));
        s.only(12);
        assert_eq!(s.in_order(&shown), [12]);
    }

    #[test]
    fn keyboard_extends_selects_all_and_jumps() {
        let shown = [10, 11, 12, 13, 14];
        let mut s = Selection::default();
        // nothing selected: ↓ starts at the top, ↑ / End at the bottom
        assert_eq!(s.step(&shown, 1, false), Some(0));
        let mut t = Selection::default();
        assert_eq!(t.step(&shown, -1, false), Some(4));
        // Shift-↓ twice: 10..12, the anchor stays on 10
        s.step(&shown, 1, true);
        s.step(&shown, 1, true);
        assert_eq!(s.in_order(&shown), [10, 11, 12]);
        // Shift-↑ shrinks it back towards the anchor
        s.step(&shown, -1, true);
        assert_eq!(s.in_order(&shown), [10, 11]);
        // Shift-End: to the last row
        assert_eq!(s.jump(&shown, true, true), Some(4));
        assert_eq!(s.in_order(&shown), shown);
        // Home alone: only the first
        assert_eq!(s.jump(&shown, false, false), Some(0));
        assert_eq!(Selection::default().jump(&[], true, false), None);
        assert_eq!(s.in_order(&shown), [10]);
        // ⌘A, then ↓ moves from the lead (10), not from the whole block
        s.all(&shown);
        assert_eq!(s.in_order(&shown), shown);
        assert_eq!(s.step(&shown, 1, false), Some(1));
        assert_eq!(s.in_order(&shown), [11]);
        // the lead filtered out: arrows go on from the first selected row
        s.press(&shown, 3, false, false);
        s.press(&shown, 1, false, true);
        s.retain(&[10, 11, 12]);
        assert_eq!(s.step(&[10, 11, 12], 1, false), Some(2));
    }
}
