pub const MARGIN: usize = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scroll {
    pub sel: usize,
    pub top: usize,
    pub follow: bool,
    pub new_below: usize,
}

fn starts(h: &[usize]) -> Vec<usize> {
    let mut acc = 0;
    h.iter()
        .map(|x| {
            let s = acc;
            acc += x;
            s
        })
        .collect()
}

fn margin(view: usize) -> usize {
    MARGIN.min(view.saturating_sub(1) / 2)
}

fn max_top(h: &[usize], view: usize) -> usize {
    h.iter().sum::<usize>().saturating_sub(view)
}

impl Scroll {
    fn span(&self, h: &[usize]) -> (usize, usize) {
        let s = starts(h).get(self.sel).copied().unwrap_or(0);
        (s, s + h.get(self.sel).copied().unwrap_or(0))
    }

    fn tall(&self, h: &[usize], view: usize) -> bool {
        h.get(self.sel).copied().unwrap_or(0) + 2 * margin(view) > view
    }

    fn at_bottom(&self, h: &[usize], view: usize) -> bool {
        !h.is_empty() && self.sel + 1 == h.len() && self.top >= max_top(h, view)
    }

    pub fn clamp(&mut self, h: &[usize], view: usize) {
        if h.is_empty() {
            *self = Scroll {
                follow: self.follow,
                ..Scroll::default()
            };
            return;
        }
        self.sel = self.sel.min(h.len() - 1);
        self.top = self.top.min(max_top(h, view));
    }

    pub fn ensure(&mut self, h: &[usize], view: usize) {
        self.clamp(h, view);
        if h.is_empty() || view == 0 {
            return;
        }
        let (s, e) = self.span(h);
        let m = margin(view);
        if !self.tall(h, view) {
            if s < self.top + m {
                self.top = s.saturating_sub(m);
            } else if e + m > self.top + view {
                self.top = e + m - view;
            }
        } else if s >= self.top + view || e <= self.top {
            self.top = s.saturating_sub(m);
        }
        self.clamp(h, view);
    }

    fn pick_visible(&mut self, h: &[usize], view: usize) {
        let st = starts(h);
        let first = st
            .iter()
            .position(|&s| s >= self.top && s < self.top + view);
        let containing = st.iter().rposition(|&s| s <= self.top);
        if let Some(i) = first.or(containing) {
            self.sel = i;
        }
    }

    pub fn down(&mut self, h: &[usize], view: usize) {
        if h.is_empty() {
            return;
        }
        let (_, e) = self.span(h);
        if self.tall(h, view) && e > self.top + view {
            self.top += 1;
        } else if self.sel + 1 < h.len() {
            self.sel += 1;
            self.ensure(h, view);
        } else {
            self.top = max_top(h, view);
        }
        self.clamp(h, view);
        if self.at_bottom(h, view) {
            self.follow = true;
            self.new_below = 0;
        }
    }

    pub fn up(&mut self, h: &[usize], view: usize) {
        if h.is_empty() {
            return;
        }
        self.follow = false;
        let (s, _) = self.span(h);
        if self.tall(h, view) && s < self.top {
            self.top -= 1;
            return;
        }
        if self.sel == 0 {
            self.top = 0;
            return;
        }
        self.sel -= 1;
        let (s, e) = self.span(h);
        if self.tall(h, view) {
            if e <= self.top || s >= self.top + view {
                self.top = (e + margin(view)).saturating_sub(view);
            }
            self.clamp(h, view);
        } else {
            self.ensure(h, view);
        }
    }

    pub fn page(&mut self, h: &[usize], view: usize, forward: bool, half: bool) {
        if h.is_empty() {
            return;
        }
        let step = if half {
            (view / 2).max(1)
        } else {
            view.saturating_sub(2).max(1)
        };
        if forward {
            self.top = (self.top + step).min(max_top(h, view));
        } else {
            self.top = self.top.saturating_sub(step);
            self.follow = false;
        }
        self.pick_visible(h, view);
        if forward && self.top >= max_top(h, view) {
            self.sel = h.len() - 1;
            self.ensure(h, view);
            self.follow = true;
            self.new_below = 0;
        }
    }

    pub fn home(&mut self) {
        self.sel = 0;
        self.top = 0;
        self.follow = false;
    }

    pub fn end(&mut self, h: &[usize], view: usize) {
        if h.is_empty() {
            return;
        }
        self.sel = h.len() - 1;
        self.top = max_top(h, view);
        self.follow = true;
        self.new_below = 0;
    }

    pub fn jump(&mut self, h: &[usize], view: usize, idx: usize) {
        if idx >= h.len() {
            return;
        }
        self.follow = false;
        self.sel = idx;
        let (s, _) = self.span(h);
        if self.tall(h, view) {
            self.top = s.saturating_sub(margin(view));
        }
        self.ensure(h, view);
    }

    pub fn wheel(&mut self, h: &[usize], view: usize, lines: isize) {
        if h.is_empty() {
            return;
        }
        if lines < 0 {
            self.follow = false;
            self.top = self.top.saturating_sub(lines.unsigned_abs());
        } else {
            self.top = (self.top + lines as usize).min(max_top(h, view));
        }
        let (s, e) = self.span(h);
        if e <= self.top || s >= self.top + view {
            self.pick_visible(h, view);
        }
    }

    pub fn anchor(&self, h: &[usize]) -> isize {
        self.span(h).0 as isize - self.top as isize
    }

    pub fn restore(&mut self, h: &[usize], view: usize, row: isize) {
        self.clamp(h, view);
        let s = self.span(h).0 as isize;
        self.top = (s - row).max(0) as usize;
        self.clamp(h, view);
    }

    pub fn appended(&mut self, h: &[usize], view: usize, added: usize) {
        if added == 0 {
            return;
        }
        if self.follow {
            self.end(h, view);
        } else {
            self.new_below += added;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visible(s: &Scroll, h: &[usize]) -> (usize, usize) {
        let st = starts(h);
        (st[s.sel] - s.top, st[s.sel] + h[s.sel] - s.top)
    }

    #[test]
    fn moving_down_keeps_three_lines_of_context_below() {
        let h = vec![2; 20];
        let view = 12;
        let mut s = Scroll::default();
        for _ in 0..10 {
            s.down(&h, view);
            let (_, end) = visible(&s, &h);
            assert!(end + MARGIN <= view, "{s:?}");
        }
        assert_eq!(s.sel, 10);
    }

    #[test]
    fn tall_items_scroll_line_by_line_before_moving_on() {
        let h = vec![2, 30, 2];
        let view = 10;
        let mut s = Scroll::default();
        s.down(&h, view);
        assert_eq!(s.sel, 1);
        let top = s.top;
        s.down(&h, view);
        assert_eq!((s.sel, s.top), (1, top + 1));
        for _ in 0..40 {
            s.down(&h, view);
        }
        assert_eq!(s.sel, 2);
        for _ in 0..3 {
            s.up(&h, view);
        }
        assert_eq!(s.sel, 1);
        assert!(
            s.top + view >= 32,
            "entering a tall item from below shows its tail: {s:?}"
        );
    }

    #[test]
    fn expanding_keeps_the_selected_header_on_the_same_row() {
        let mut h = vec![3; 10];
        let view = 15;
        let mut s = Scroll::default();
        for _ in 0..6 {
            s.down(&h, view);
        }
        let row = s.anchor(&h);
        h[6] = 20;
        s.restore(&h, view, row);
        assert_eq!(s.anchor(&h), row);
        h[2] = 9;
        s.restore(&h, view, row);
        assert_eq!(s.anchor(&h), row);
    }

    #[test]
    fn new_items_follow_only_when_at_the_bottom() {
        let mut h = vec![2; 10];
        let view = 8;
        let mut s = Scroll::default();
        s.end(&h, view);
        h.push(2);
        s.appended(&h, view, 1);
        assert_eq!((s.sel, s.new_below), (10, 0));
        s.up(&h, view);
        h.push(2);
        h.push(2);
        let before = s.clone();
        s.appended(&h, view, 2);
        assert_eq!((s.sel, s.top), (before.sel, before.top));
        assert_eq!(s.new_below, 2);
        s.end(&h, view);
        assert_eq!((s.sel, s.new_below, s.follow), (12, 0, true));
    }

    #[test]
    fn paging_selects_the_first_item_on_screen_and_wheel_keeps_selection_visible() {
        let h = vec![3; 20];
        let view = 10;
        let mut s = Scroll::default();
        s.page(&h, view, true, false);
        assert_eq!(s.top, 8);
        assert_eq!(s.sel, 3);
        s.page(&h, view, false, true);
        assert_eq!(s.top, 3);
        assert_eq!(s.sel, 1);
        s.wheel(&h, view, 30);
        let (a, b) = visible(&s, &h);
        assert!(b > 0 && (a as isize) < view as isize);
    }

    #[test]
    fn empty_and_tiny_views_do_not_panic() {
        let mut s = Scroll::default();
        s.down(&[], 5);
        s.up(&[], 5);
        s.page(&[], 5, true, false);
        s.end(&[], 5);
        s.ensure(&[4, 4], 0);
        s.ensure(&[4, 4], 1);
        s.down(&[4, 4], 1);
        s.up(&[4, 4], 1);
    }
}
