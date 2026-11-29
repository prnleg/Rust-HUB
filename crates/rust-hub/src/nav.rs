//! Focus navigation, independent of the UI so it can be unit-tested.
//! Keyboard and gamepad both produce an [`Action`]; [`Nav::apply`] moves the focus.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    Select,
    Back,
    PrevTab,
    NextTab,
    Home,
    /// Y: secondary action on the focused card (remove from Continue watching); space on the
    /// search keyboard.
    Option,
    /// X: delete a letter on the search keyboard.
    Erase,
    /// Start / Menu: from the search keyboard to the results.
    Menu,
    /// LT / RT: jump several rows up / down (long pages: TV categories).
    PageUp,
    PageDown,
    /// View: what the buttons do on this screen.
    Help,
}

impl Action {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "up" => Self::Up,
            "down" => Self::Down,
            "left" => Self::Left,
            "right" => Self::Right,
            "select" => Self::Select,
            "back" => Self::Back,
            "prev-tab" => Self::PrevTab,
            "next-tab" => Self::NextTab,
            "home" => Self::Home,
            "option" => Self::Option,
            "erase" => Self::Erase,
            "menu" => Self::Menu,
            "page-up" => Self::PageUp,
            "page-down" => Self::PageDown,
            "help" => Self::Help,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Select => "select",
            Self::Back => "back",
            Self::PrevTab => "prev-tab",
            Self::NextTab => "next-tab",
            Self::Home => "home",
            Self::Option => "option",
            Self::Erase => "erase",
            Self::Menu => "menu",
            Self::PageUp => "page-up",
            Self::PageDown => "page-down",
            Self::Help => "help",
        }
    }
}

/// Rows jumped by LT / RT.
const PAGE: usize = 4;

/// What happened after an action.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing changed (edge reached, unknown action).
    None,
    /// Focus moved inside the current tab.
    Moved,
    /// A different tab is now selected; the page content must be rebuilt.
    TabChanged,
    /// The focused item was activated.
    Activate { tab: usize, row: usize, col: usize },
}

#[derive(Debug)]
pub struct Nav {
    pub tab_count: usize,
    pub tab: usize,
    pub in_tabs: bool,
    pub row: usize,
    /// Focused column per row (remembered when moving between rows).
    pub cols: Vec<usize>,
    /// Number of items per row in the current tab. A launcher page is one row with one item.
    row_lens: Vec<usize>,
}

impl Nav {
    pub fn new(tab_count: usize, row_lens: Vec<usize>) -> Self {
        let mut nav = Self {
            tab_count,
            tab: 0,
            in_tabs: false,
            row: 0,
            cols: Vec::new(),
            row_lens: Vec::new(),
        };
        nav.set_rows(row_lens);
        nav
    }

    /// Replace the rows (after a tab change or new data). Resets row/column focus.
    pub fn set_rows(&mut self, row_lens: Vec<usize>) {
        self.cols = vec![0; row_lens.len()];
        self.row_lens = row_lens;
        self.row = 0;
        if self.row_lens.is_empty() {
            self.in_tabs = true;
        }
    }

    pub fn apply(&mut self, action: Action) -> Outcome {
        match action {
            Action::PrevTab => self.switch_tab(self.tab.checked_sub(1)),
            Action::NextTab => self.switch_tab(Some(self.tab + 1)),
            Action::Home => {
                if self.tab == 0 && self.in_tabs {
                    Outcome::None
                } else {
                    self.in_tabs = true;
                    self.switch_tab(Some(0)).or_moved()
                }
            }
            Action::PageUp | Action::PageDown if !self.in_tabs && !self.row_lens.is_empty() => {
                let last = self.row_lens.len() - 1;
                let to = if action == Action::PageUp {
                    self.row.saturating_sub(PAGE)
                } else {
                    (self.row + PAGE).min(last)
                };
                if to == self.row {
                    Outcome::None
                } else {
                    self.row = to;
                    Outcome::Moved
                }
            }
            Action::PageDown if self.in_tabs && !self.row_lens.is_empty() => {
                self.in_tabs = false;
                Outcome::Moved
            }
            _ if self.in_tabs => self.apply_tabs(action),
            _ => self.apply_rows(action),
        }
    }

    fn switch_tab(&mut self, to: Option<usize>) -> Outcome {
        match to {
            Some(t) if t < self.tab_count && t != self.tab => {
                self.tab = t;
                Outcome::TabChanged
            }
            _ => Outcome::None,
        }
    }

    fn apply_tabs(&mut self, action: Action) -> Outcome {
        match action {
            Action::Left => self.switch_tab(self.tab.checked_sub(1)),
            Action::Right => self.switch_tab(Some(self.tab + 1)),
            Action::Down | Action::Select if !self.row_lens.is_empty() => {
                self.in_tabs = false;
                Outcome::Moved
            }
            Action::Back if self.tab != 0 => self.switch_tab(Some(0)),
            _ => Outcome::None,
        }
    }

    fn apply_rows(&mut self, action: Action) -> Outcome {
        let Some(&len) = self.row_lens.get(self.row) else {
            self.in_tabs = true; // nothing below the tab bar
            return Outcome::Moved;
        };
        let Some(col) = self.cols.get_mut(self.row) else {
            self.in_tabs = true;
            return Outcome::Moved;
        };
        match action {
            Action::Left if *col > 0 => {
                *col -= 1;
                Outcome::Moved
            }
            Action::Right if *col + 1 < len => {
                *col += 1;
                Outcome::Moved
            }
            Action::Up if self.row > 0 => {
                self.row -= 1;
                Outcome::Moved
            }
            Action::Up | Action::Back => {
                self.in_tabs = true;
                Outcome::Moved
            }
            Action::Down if self.row + 1 < self.row_lens.len() => {
                self.row += 1;
                Outcome::Moved
            }
            Action::Select => Outcome::Activate {
                tab: self.tab,
                row: self.row,
                col: *col,
            },
            _ => Outcome::None,
        }
    }
}

impl Outcome {
    fn or_moved(self) -> Self {
        if self == Outcome::None {
            Outcome::Moved
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nav() -> Nav {
        Nav::new(3, vec![5, 2])
    }

    #[test]
    fn moves_inside_rows_and_clamps() {
        let mut n = nav();
        assert_eq!(n.apply(Action::Left), Outcome::None);
        for _ in 0..10 {
            n.apply(Action::Right);
        }
        assert_eq!(n.cols[0], 4);
        assert_eq!(n.apply(Action::Down), Outcome::Moved);
        assert_eq!(n.apply(Action::Down), Outcome::None);
        assert_eq!(n.row, 1);
    }

    #[test]
    fn remembers_column_per_row() {
        let mut n = nav();
        n.apply(Action::Right);
        n.apply(Action::Right);
        n.apply(Action::Down);
        n.apply(Action::Up);
        assert_eq!(n.cols[0], 2);
    }

    #[test]
    fn up_from_first_row_goes_to_tabs_and_back_down() {
        let mut n = nav();
        n.apply(Action::Up);
        assert!(n.in_tabs);
        assert_eq!(n.apply(Action::Right), Outcome::TabChanged);
        assert_eq!(n.tab, 1);
        n.apply(Action::Down);
        assert!(!n.in_tabs);
    }

    #[test]
    fn select_activates_focused_item() {
        let mut n = nav();
        n.apply(Action::Down);
        n.apply(Action::Right);
        assert_eq!(
            n.apply(Action::Select),
            Outcome::Activate {
                tab: 0,
                row: 1,
                col: 1
            }
        );
    }

    #[test]
    fn home_goes_to_first_tab() {
        let mut n = nav();
        n.apply(Action::NextTab);
        n.apply(Action::NextTab);
        assert_eq!(n.apply(Action::Home), Outcome::TabChanged);
        assert_eq!(n.tab, 0);
        assert!(n.in_tabs);
        assert_eq!(n.apply(Action::Home), Outcome::None);
    }

    #[test]
    fn back_from_tabs_returns_to_home_tab() {
        let mut n = nav();
        n.apply(Action::NextTab);
        n.in_tabs = true;
        assert_eq!(n.apply(Action::Back), Outcome::TabChanged);
        assert_eq!(n.tab, 0);
    }

    #[test]
    fn tab_switch_stays_in_bounds() {
        let mut n = nav();
        assert_eq!(n.apply(Action::PrevTab), Outcome::None);
        n.apply(Action::NextTab);
        n.apply(Action::NextTab);
        assert_eq!(n.apply(Action::NextTab), Outcome::None);
        assert_eq!(n.tab, 2);
    }
}
