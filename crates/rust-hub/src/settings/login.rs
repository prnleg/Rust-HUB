//! Stremio sign-in screen: two fields + an on-screen keyboard. The password goes to hub-server
//! once (it keeps only the auth key) and is dropped from memory right after.

use slint::{ModelRc, SharedString, VecModel};

use crate::nav::Action;
use crate::search::{Edge, key_move};
use crate::{App, AppWindow, content};

// ---------- sign-in keyboard ----------
pub(super) const GRID: usize = 42;
pub(super) const CHARS: [&str; GRID] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "@", ".",
    "_", "-", "+", "!",
];
pub(super) const TOTAL: usize = GRID + 3; // + Shift, Delete, Next / Sign in

pub struct Login {
    /// 0 = email, 1 = password
    pub(super) field: usize,
    pub(super) email: String,
    pub(super) password: String,
    pub(super) key: usize,
    pub(super) shift: bool,
    pub(super) busy: bool,
}

impl App {
    pub(crate) fn open_login(&mut self, ui: &AppWindow) {
        if self.base.is_none() {
            self.show_toast(ui, "Sign-in needs hub-server".into());
            return;
        }
        self.login = Some(Login {
            field: 0,
            email: String::new(),
            password: String::new(),
            key: 0,
            shift: false,
            busy: false,
        });
        ui.set_l_status(
            "Your Stremio email and password. Only a sign-in key is kept, on the home server."
                .into(),
        );
        self.login_sync(ui);
        ui.set_l_open(true);
    }

    pub(crate) fn close_login(&mut self, ui: &AppWindow) {
        self.login = None; // drops the typed password
        ui.set_l_open(false);
        ui.set_l_pass(SharedString::new());
        ui.set_l_email(SharedString::new());
    }

    pub(crate) fn login_sync(&self, ui: &AppWindow) {
        let Some(l) = &self.login else { return };
        let mut keys: Vec<SharedString> = CHARS
            .iter()
            .map(|c| {
                if l.shift {
                    c.to_uppercase()
                } else {
                    c.to_string()
                }
                .into()
            })
            .collect();
        keys.push(if l.shift { "abc" } else { "Shift" }.into());
        keys.push("Delete".into());
        keys.push(if l.field == 0 { "Next" } else { "Sign in" }.into());
        ui.set_l_keys(ModelRc::new(VecModel::from(keys)));
        ui.set_l_key(if l.busy { -1 } else { l.key as i32 });
        ui.set_l_field(l.field as i32);
        ui.set_l_email(l.email.as_str().into());
        ui.set_l_pass("•".repeat(l.password.chars().count()).into());
        ui.set_l_busy(l.busy);
    }

    /// Input while the sign-in screen is open.
    pub fn login_action(&mut self, ui: &AppWindow, action: Action) {
        let Some(l) = self.login.as_mut() else { return };
        if l.busy {
            return;
        }
        match action {
            Action::Up | Action::Down | Action::Left | Action::Right => {
                match key_move(l.key, action, GRID, TOTAL) {
                    Ok(k) => l.key = k,
                    Err(Edge::Up) if l.field == 1 => l.field = 0,
                    Err(_) => return,
                }
            }
            Action::Back if l.field == 1 => l.field = 0,
            Action::Back | Action::Home => {
                self.close_login(ui);
                return;
            }
            Action::Select => {
                let field = if l.field == 0 {
                    &mut l.email
                } else {
                    &mut l.password
                };
                match l.key {
                    k if k < GRID => {
                        let c = CHARS[k];
                        field.push_str(&if l.shift {
                            c.to_uppercase()
                        } else {
                            c.to_string()
                        });
                    }
                    k if k == GRID => l.shift = !l.shift,
                    k if k == GRID + 1 => {
                        field.pop();
                    }
                    _ if l.field == 0 => {
                        if l.email.contains('@') {
                            l.field = 1;
                        } else {
                            ui.set_l_status("That doesn't look like an email address".into());
                        }
                    }
                    _ => {
                        if l.password.is_empty() {
                            return;
                        }
                        l.busy = true;
                        let (email, password) = (l.email.clone(), std::mem::take(&mut l.password));
                        ui.set_l_status("Signing in…".into());
                        self.login_sync(ui);
                        self.account_call(ui, move |b| content::login(b, &email, &password));
                        return;
                    }
                }
            }
            _ => return,
        }
        self.login_sync(ui);
    }
}
