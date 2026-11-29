//! View button: a card with what each button does on the current screen.

use slint::{ModelRc, VecModel};

use crate::{App, AppWindow, SettingRow};

impl App {
    pub(crate) fn show_help(&self, ui: &AppWindow) {
        let tab = self.tabs[self.nav.tab].name;
        let (title, rows): (&str, Vec<(&str, &str)>) = if self.np.open {
            (
                "Now Playing",
                vec![
                    ("A", "Play / pause on the phone"),
                    ("← →", "Previous / next song"),
                    ("B", "Close (Y on the tab bar opens it again)"),
                ],
            )
        } else if self.login.is_some() {
            (
                "Sign in",
                vec![("A", "Type the focused key"), ("B", "Cancel")],
            )
        } else if let Some(d) = &self.details {
            if d.picker_open() {
                (
                    "Choose a stream",
                    vec![
                        ("A", "Play this stream"),
                        ("LB / RB", "Audio: All · Portuguese · English …"),
                        (
                            "↑ ↓",
                            "Move through the list (rest on one to see its audio tracks)",
                        ),
                        ("B", "Back to the title"),
                    ],
                )
            } else {
                (
                    "Title page",
                    vec![
                        ("A", "Play / choose stream / My list / trailer"),
                        ("↑ ↓", "Buttons · seasons · episodes"),
                        ("B", "Back"),
                        ("Xbox", "Home"),
                    ],
                )
            }
        } else if self.on_search_tab() && self.search.keys {
            (
                "Search",
                vec![
                    ("A", "Type the letter"),
                    ("X", "Delete a letter"),
                    ("Y", "Space"),
                    ("Start", "Go to the results"),
                    ("→ from the last column", "Delete · Space · Clear"),
                    ("Phone", "Type on the phone remote: Search on the TV"),
                ],
            )
        } else {
            let mut v = vec![
                ("A", "Open / play"),
                ("LB / RB", "Previous / next tab"),
                ("LT / RT", "Jump 4 rows up / down"),
                ("B", "Back · tab bar"),
                ("Xbox", "Home tab"),
            ];
            match tab {
                "TV" => {
                    v.push(("Y", "Add / remove a channel from Favorites"));
                    v.push(("B in a category", "Back to the categories"));
                    v.push(("In the player", "↑ ↓ change channel · Menu sleep timer"));
                }
                "Games" => {
                    v.push((
                        "A on a console",
                        "Its games A–Z (↑ ↓ letters, LT / RT 4 at a time) · B back",
                    ));
                    v.push(("Search tab", "Finds games by name on every console"));
                    v.push((
                        "In a game",
                        "Xbox quits (progress kept) · hold View: RB save, LB load, Y menu",
                    ));
                }
                "Home" => {
                    v.push(("Y", "Continue watching: remove · TV: Favorites"));
                    v.push(("Y on the tab bar", "Now Playing (music from a phone)"));
                }
                _ => {}
            }
            v.push((
                "In the player",
                "B stop · X subtitles · Y audio · Menu sleep timer",
            ));
            ("Buttons", v)
        };
        let model: Vec<SettingRow> = rows
            .into_iter()
            .map(|(k, w)| SettingRow {
                label: k.into(),
                value: w.into(),
            })
            .collect();
        ui.set_help_title(title.into());
        ui.set_help_rows(ModelRc::new(VecModel::from(model)));
        ui.set_help_open(true);
    }
}
