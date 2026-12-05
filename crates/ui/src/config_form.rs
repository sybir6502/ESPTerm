//! Formularz ustawień ogólnych (`config.toml`): klawiatura, autostart,
//! nazwa w sieci i sieci Wi-Fi.

use crate::form::{Form, Row, RowKind};
use session::{Config, KeyboardLayout, WifiNetwork};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Keyboard,
    Autostart,
    Hostname,
    HeadWifi,
    Ssid(usize),
    Password(usize),
    AddWifi,
}

pub struct ConfigForm {
    pub config: Config,
    /// Sesje do wyboru autostartu: (identyfikator, nazwa).
    sessions: Vec<(String, String)>,
}

const LAYOUTS: [KeyboardLayout; 3] = [
    KeyboardLayout::PlProgrammer,
    KeyboardLayout::Us,
    KeyboardLayout::De,
];

impl ConfigForm {
    pub fn new(config: Config, sessions: Vec<(String, String)>) -> Self {
        ConfigForm { config, sessions }
    }

    /// Gotowa konfiguracja: sieci z pustym SSID są usuwane.
    pub fn result(&self) -> Config {
        let mut c = self.config.clone();
        c.wifi.retain(|n| !n.ssid.trim().is_empty());
        c
    }
}

fn layout_name(l: KeyboardLayout) -> &'static str {
    match l {
        KeyboardLayout::PlProgrammer => "polska (programisty)",
        KeyboardLayout::Us => "US",
        KeyboardLayout::De => "niemiecka",
    }
}

impl Form for ConfigForm {
    type Id = Field;

    fn title(&self) -> String {
        "Ustawienia".into()
    }

    fn rows(&self) -> Vec<Row<Field>> {
        use RowKind::*;
        let c = &self.config;
        let autostart = match &c.autostart {
            None => "wyłączony".to_string(),
            Some(id) => self
                .sessions
                .iter()
                .find(|(i, _)| i == id)
                .map(|(_, name)| name.clone())
                .unwrap_or_else(|| format!("{id} (nie ma takiej sesji)")),
        };
        let mut r = vec![
            Row::new(
                Field::Keyboard,
                "Układ klawiatury",
                layout_name(c.keyboard),
                Choice,
            )
            .hint("Polska programisty: polskie znaki z prawym Alt"),
            Row::new(Field::Autostart, "Autostart", autostart, Choice)
                .hint("Sesja uruchamiana 5 s po włączeniu (dowolny klawisz przerywa)"),
            Row::new(
                Field::Hostname,
                "Nazwa w sieci",
                &c.hostname,
                Text { masked: false },
            )
            .hint("Nazwa urządzenia widoczna w routerze (litery, cyfry, „-”)"),
            Row::new(
                Field::HeadWifi,
                "Sieci Wi-Fi (próbowane po kolei)",
                "",
                Header,
            ),
        ];
        for (i, n) in c.wifi.iter().enumerate() {
            let pass = match &n.password {
                None => "(sieć otwarta)".to_string(),
                Some(p) => "*".repeat(p.chars().count().min(16)),
            };
            r.push(
                Row::new(
                    Field::Ssid(i),
                    format!("{}. nazwa (SSID)", i + 1),
                    &n.ssid,
                    Text { masked: false },
                )
                .hint("Del czyści nazwę: sieć zostanie usunięta przy zapisie"),
            );
            r.push(
                Row::new(
                    Field::Password(i),
                    format!("{}. hasło", i + 1),
                    pass,
                    Text { masked: true },
                )
                .hint("Enter: wpisz nowe hasło (puste = sieć otwarta)"),
            );
        }
        r.push(Row::new(Field::AddWifi, "Dodaj sieć Wi-Fi", "", Button));
        r
    }

    fn cycle(&mut self, id: Field, fwd: bool) {
        let c = &mut self.config;
        match id {
            Field::Keyboard => {
                let i = LAYOUTS.iter().position(|l| *l == c.keyboard).unwrap_or(0);
                let n = LAYOUTS.len();
                c.keyboard = LAYOUTS[if fwd { (i + 1) % n } else { (i + n - 1) % n }];
            }
            Field::Autostart => {
                // Lista: brak, potem kolejne sesje.
                let n = self.sessions.len() + 1;
                let cur = match &c.autostart {
                    None => 0,
                    Some(id) => self
                        .sessions
                        .iter()
                        .position(|(i, _)| i == id)
                        .map_or(0, |p| p + 1),
                };
                let next = if fwd {
                    (cur + 1) % n
                } else {
                    (cur + n - 1) % n
                };
                c.autostart = (next > 0).then(|| self.sessions[next - 1].0.clone());
            }
            _ => {}
        }
    }

    fn set(&mut self, id: Field, text: &str) -> Result<(), String> {
        let c = &mut self.config;
        match id {
            Field::Hostname => {
                if text.is_empty()
                    || text.len() > 32
                    || !text
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
                {
                    return Err("nazwa: 1–32 znaki, litery, cyfry i „-”".into());
                }
                c.hostname = text.into();
            }
            Field::Ssid(i) => {
                if text.len() > 32 {
                    return Err("SSID może mieć najwyżej 32 bajty".into());
                }
                if let Some(n) = c.wifi.get_mut(i) {
                    n.ssid = text.into();
                }
            }
            Field::Password(i) => {
                if !text.is_empty() && !(8..=63).contains(&text.len()) {
                    return Err("hasło Wi-Fi ma 8–63 znaki (puste = sieć otwarta)".into());
                }
                if let Some(n) = c.wifi.get_mut(i) {
                    n.password = (!text.is_empty()).then(|| text.into());
                }
            }
            _ => return Err("użyj ←→ albo Enter".into()),
        }
        Ok(())
    }

    fn press(&mut self, id: Field) {
        if id == Field::AddWifi {
            self.config.wifi.push(WifiNetwork {
                ssid: String::new(),
                password: None,
            });
        }
    }

    fn check(&self) -> Vec<(Option<Field>, String)> {
        let mut errs = Vec::new();
        for (i, n) in self.config.wifi.iter().enumerate() {
            let p = n.password.as_deref().unwrap_or("");
            if !n.ssid.trim().is_empty() && !p.is_empty() && !(8..=63).contains(&p.len()) {
                errs.push((Some(Field::Password(i)), "hasło Wi-Fi ma 8–63 znaki".into()));
            }
        }
        errs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::{Editor, EditorAction};
    use term_core::Key;

    fn editor() -> Editor<ConfigForm> {
        Editor::new(ConfigForm::new(
            Config::default(),
            vec![("router".into(), "Router Cisco".into())],
        ))
    }

    fn typ(e: &mut Editor<ConfigForm>, text: &str) {
        for c in text.chars() {
            e.key(Key::Char(c));
        }
    }

    #[test]
    fn add_wifi_network_and_autostart() {
        let mut e = editor();
        e.key(Key::Down); // autostart
        e.key(Key::Right);
        assert_eq!(e.form.config.autostart.as_deref(), Some("router"));
        e.key(Key::End); // „dodaj sieć”
        assert_eq!(e.selected_id(), Some(Field::AddWifi));
        e.key(Key::Enter);
        // Po dodaniu kursor stoi od razu na nazwie nowej sieci.
        assert_eq!(e.selected_id(), Some(Field::Ssid(0)));
        typ(&mut e, "UPC3131290");
        e.key(Key::Down); // zatwierdza i przechodzi do hasła
        e.key(Key::Enter);
        typ(&mut e, "krotkie");
        e.key(Key::Enter);
        assert_eq!(e.form.config.wifi[0].password, None, "za krótkie hasło");
        typ(&mut e, "1");
        e.key(Key::Enter);
        assert_eq!(e.key(Key::F(2)), EditorAction::Save);
        let c = e.form.result();
        assert_eq!(c.wifi.len(), 1);
        assert_eq!(c.wifi[0].ssid, "UPC3131290");
        assert_eq!(c.wifi[0].password.as_deref(), Some("krotkie1"));
    }

    #[test]
    fn empty_ssid_removes_network() {
        let mut cfg = Config::default();
        cfg.wifi.push(WifiNetwork {
            ssid: "Stara".into(),
            password: None,
        });
        let mut e = Editor::new(ConfigForm::new(cfg, vec![]));
        e.key(Key::End);
        e.key(Key::Up);
        e.key(Key::Up);
        assert_eq!(e.selected_id(), Some(Field::Ssid(0)));
        e.key(Key::Delete);
        assert!(e.form.result().wifi.is_empty());
    }

    #[test]
    fn keyboard_layout_cycles() {
        let mut e = editor();
        e.key(Key::Right);
        assert_eq!(e.form.config.keyboard, KeyboardLayout::Us);
        e.key(Key::Left);
        e.key(Key::Left);
        assert_eq!(e.form.config.keyboard, KeyboardLayout::De);
    }
}
