//! Menu wyboru sesji, pokazywane przy starcie i po zakończeniu sesji.
//!
//! Sterowanie: strzałki, PgUp/PgDn, Home/End, Enter; cyfry 1–9 od razu
//! uruchamiają sesję o tym numerze; E edytuje, N tworzy nową sesję, D usuwa
//! (z potwierdzeniem), U otwiera ustawienia. Odliczanie autostartu przerywa
//! dowolny klawisz.

use crate::form::{fit, goto, pad};
use session::{BluetoothRole, Session, Transport};
use term_core::{Key, Terminal};

/// Pozycja menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Krótki opis łącza, np. „UART 9600 8N1”.
    pub detail: String,
    /// Powód, dla którego sesji nie da się uruchomić (błąd pliku,
    /// nieobsługiwane łącze). `None` = można uruchomić.
    pub problem: Option<String>,
    /// Sesja wbudowana: nie da się jej usunąć, edycja tworzy nową sesję.
    pub fixed: bool,
}

impl Entry {
    pub fn new(session: &Session, problem: Option<String>) -> Self {
        Entry {
            name: session.name.clone(),
            detail: describe_transport(&session.transport),
            problem,
            fixed: false,
        }
    }

    /// Pozycja dla pliku, którego nie udało się wczytać.
    pub fn broken(id: &str, error: String) -> Self {
        Entry {
            name: format!("{id}.toml"),
            detail: "błąd pliku".into(),
            problem: Some(error),
            fixed: false,
        }
    }
}

/// Krótki opis łącza sesji.
pub fn describe_transport(t: &Transport) -> String {
    match t {
        Transport::Serial(s) => format!("UART {}", s.summary()),
        Transport::Bluetooth(b) => match (b.role, &b.address) {
            (BluetoothRole::Client, Some(a)) => format!("Bluetooth → {a}"),
            (BluetoothRole::Client, None) => "Bluetooth (klient)".into(),
            (BluetoothRole::Server, _) => format!("Bluetooth „{}”", b.device_name),
        },
        Transport::Telnet(t) => format!("telnet {}:{}", t.host, t.port),
        Transport::Ssh(s) => format!("SSH {}@{}", s.user, s.host),
    }
}

/// Co ma zrobić program po klawiszu albo upływie czasu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// Uruchom sesję o tym indeksie.
    Start(usize),
    /// Edytuj sesję.
    Edit(usize),
    /// Utwórz nową sesję.
    New,
    /// Usuń sesję (użytkownik już potwierdził).
    Delete(usize),
    /// Ustawienia ogólne.
    Settings,
}

pub struct Menu {
    title: String,
    entries: Vec<Entry>,
    selected: usize,
    top: usize,
    /// Informacja pod tytułem (np. „brak karty SD”).
    info: Option<String>,
    /// Komunikat o błędzie (np. jak zakończyła się poprzednia sesja).
    message: Option<String>,
    /// Autostart: (indeks, pozostałe sekundy).
    countdown: Option<(usize, u32)>,
    /// Czeka na potwierdzenie usunięcia tej pozycji.
    confirm_delete: Option<usize>,
    dirty: bool,
}

/// Wiersze ekranu zajęte poza listą: tytuł, info, odstępy, komunikaty, pomoc.
const LIST_TOP: usize = 4;
const BOTTOM_ROWS: usize = 5;

impl Menu {
    pub fn new(title: impl Into<String>, entries: Vec<Entry>) -> Self {
        Menu {
            title: title.into(),
            entries,
            selected: 0,
            top: 0,
            info: None,
            message: None,
            countdown: None,
            confirm_delete: None,
            dirty: true,
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn select(&mut self, index: usize) {
        if index < self.entries.len() {
            self.selected = index;
            self.dirty = true;
        }
    }

    pub fn set_info(&mut self, info: Option<String>) {
        self.info = info;
        self.dirty = true;
    }

    pub fn set_message(&mut self, message: Option<String>) {
        self.message = message;
        self.dirty = true;
    }

    /// Uruchamia odliczanie: po `secs` sekundach startuje sesja `index`.
    pub fn start_countdown(&mut self, index: usize, secs: u32) {
        if index < self.entries.len() && self.entries[index].problem.is_none() {
            self.select(index);
            self.countdown = Some((index, secs));
            self.dirty = true;
        }
    }

    /// Wywoływane co sekundę.
    pub fn tick_second(&mut self) -> Action {
        match self.countdown {
            Some((index, secs)) if secs <= 1 => {
                self.countdown = None;
                self.dirty = true;
                Action::Start(index)
            }
            Some((index, secs)) => {
                self.countdown = Some((index, secs - 1));
                self.dirty = true;
                Action::None
            }
            None => Action::None,
        }
    }

    pub fn key(&mut self, key: Key) -> Action {
        if self.countdown.take().is_some() {
            self.dirty = true;
        }
        if let Some(i) = self.confirm_delete.take() {
            self.dirty = true;
            return match key {
                Key::Char('t' | 'T') => Action::Delete(i),
                _ => Action::None,
            };
        }
        match key {
            Key::Char('n' | 'N') => return Action::New,
            Key::Char('u' | 'U') => return Action::Settings,
            _ => {}
        }
        let n = self.entries.len();
        if n == 0 {
            return Action::None;
        }
        let page = self.list_rows_hint();
        match key {
            Key::Up => self.select(self.selected.saturating_sub(1)),
            Key::Down => self.select((self.selected + 1).min(n - 1)),
            Key::PageUp => self.select(self.selected.saturating_sub(page)),
            Key::PageDown => self.select((self.selected + page).min(n - 1)),
            Key::Home => self.select(0),
            Key::End => self.select(n - 1),
            Key::Enter => return self.activate(self.selected),
            Key::Char('e' | 'E') => {
                let e = &self.entries[self.selected];
                if e.problem.is_some() && e.detail == "błąd pliku" {
                    self.set_message(Some(
                        "Pliku z błędem nie da się edytować tutaj; popraw go na karcie albo usuń (D)"
                            .into(),
                    ));
                } else {
                    return Action::Edit(self.selected);
                }
            }
            Key::Char('d' | 'D') | Key::Delete => {
                if self.entries[self.selected].fixed {
                    self.set_message(Some("Sesji wbudowanej nie można usunąć".into()));
                } else {
                    self.confirm_delete = Some(self.selected);
                    self.set_message(None);
                }
            }
            Key::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                if i < n {
                    self.select(i);
                    return self.activate(i);
                }
            }
            _ => {}
        }
        Action::None
    }

    fn activate(&mut self, index: usize) -> Action {
        match &self.entries[index].problem {
            Some(p) => {
                let msg = format!("{}: {p}", self.entries[index].name);
                self.set_message(Some(msg));
                Action::None
            }
            None => {
                self.set_message(None);
                Action::Start(index)
            }
        }
    }

    /// Czy od ostatniego rysowania coś się zmieniło (i kasuje tę flagę).
    pub fn take_dirty(&mut self) -> bool {
        core::mem::replace(&mut self.dirty, false)
    }

    /// Liczba wierszy listy przy typowym ekranie 80×30 (do PgUp/PgDn).
    fn list_rows_hint(&self) -> usize {
        30 - LIST_TOP - BOTTOM_ROWS
    }

    /// Rysuje menu od nowa na całym ekranie terminala.
    pub fn draw(&mut self, term: &mut Terminal) {
        let (cols, rows) = (term.cols(), term.rows());
        let list_rows = rows.saturating_sub(LIST_TOP + BOTTOM_ROWS).max(1);
        // Przewiń listę tak, żeby zaznaczenie było widoczne.
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + list_rows {
            self.top = self.selected + 1 - list_rows;
        }

        let mut s = String::new();
        s.push_str("\x1b[0m\x1b[?25l\x1b[2J");

        // Tytuł na pasku.
        goto(&mut s, 0, 0);
        s.push_str("\x1b[30;46m");
        s.push_str(&pad(&format!(" {}", self.title), cols));
        s.push_str("\x1b[0m");

        goto(&mut s, 2, 2);
        match &self.info {
            Some(info) => {
                s.push_str("\x1b[33m");
                s.push_str(&fit(info, cols - 4));
            }
            None => {
                s.push_str("\x1b[1m");
                s.push_str("Wybierz sesję:");
            }
        }
        s.push_str("\x1b[0m");

        let name_w = 36.min(cols.saturating_sub(12));
        let detail_w = cols.saturating_sub(name_w + 12);
        for (row, i) in (self.top..self.entries.len()).take(list_rows).enumerate() {
            let e = &self.entries[i];
            goto(&mut s, LIST_TOP + row, 2);
            let number = if i < 9 {
                format!("{:>2} ", i + 1)
            } else {
                "   ".into()
            };
            let line = format!(
                "{number} {}  {}",
                pad(&e.name, name_w),
                pad(&e.detail, detail_w)
            );
            let style = match (i == self.selected, e.problem.is_some()) {
                (true, false) => "\x1b[30;46m",
                (true, true) => "\x1b[37;100m",
                (false, false) => "\x1b[37m",
                (false, true) => "\x1b[90m",
            };
            s.push_str(style);
            s.push_str(&pad(&line, cols - 4));
            s.push_str("\x1b[0m");
        }
        if self.top > 0 {
            goto(&mut s, LIST_TOP - 1, cols - 4);
            s.push_str("\x1b[90m↑\x1b[0m");
        }
        if self.top + list_rows < self.entries.len() {
            goto(&mut s, LIST_TOP + list_rows, cols - 4);
            s.push_str("\x1b[90m↓\x1b[0m");
        }

        if let Some(e) = self.entries.get(self.selected) {
            if let Some(p) = &e.problem {
                goto(&mut s, rows - 4, 2);
                s.push_str("\x1b[90m");
                s.push_str(&fit(p, cols - 4));
                s.push_str("\x1b[0m");
            }
        }
        if let Some(m) = &self.message {
            goto(&mut s, rows - 3, 2);
            s.push_str("\x1b[1;31m");
            s.push_str(&fit(m, cols - 4));
            s.push_str("\x1b[0m");
        }
        if let Some(i) = self.confirm_delete {
            goto(&mut s, rows - 3, 2);
            s.push_str("\x1b[1;33m");
            let text = format!(
                "Usunąć sesję „{}”? T – tak, inny klawisz – nie",
                self.entries[i].name
            );
            s.push_str(&fit(&text, cols - 4));
            s.push_str("\x1b[0m");
        }
        if let Some((i, secs)) = self.countdown {
            goto(&mut s, rows - 3, 2);
            s.push_str("\x1b[1;33m");
            let text = format!(
                "Za {secs} s uruchomię „{}”. Dowolny klawisz przerywa.",
                self.entries[i].name
            );
            s.push_str(&fit(&text, cols - 4));
            s.push_str("\x1b[0m");
        }

        goto(&mut s, rows - 1, 0);
        s.push_str("\x1b[30;47m");
        s.push_str(&pad(
            " ↑↓ wybór  Enter uruchom  E edytuj  N nowa  D usuń  U ustawienia  F12: powrót",
            cols,
        ));
        s.push_str("\x1b[0m");
        term.feed(s.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use session::{SerialSettings, Session};

    fn serial(name: &str) -> Session {
        Session {
            name: name.into(),
            terminal: Default::default(),
            transport: Transport::Serial(SerialSettings::default()),
        }
    }

    fn menu() -> Menu {
        Menu::new(
            "ESPTerm",
            vec![
                Entry::new(&serial("Router"), None),
                Entry::new(
                    &serial("SSH"),
                    Some("łącze ssh jeszcze nieobsługiwane".into()),
                ),
                Entry::broken("zly", "TOML: brak pola".into()),
            ],
        )
    }

    fn screen_text(term: &Terminal) -> Vec<String> {
        (0..term.rows())
            .map(|r| term.view_line(r).iter().map(|c| c.ch).collect())
            .collect()
    }

    #[test]
    fn navigation_and_start() {
        let mut m = menu();
        assert_eq!(m.key(Key::Down), Action::None);
        assert_eq!(m.selected(), 1);
        assert_eq!(m.key(Key::End), Action::None);
        assert_eq!(m.selected(), 2);
        assert_eq!(m.key(Key::Down), Action::None);
        assert_eq!(m.selected(), 2);
        assert_eq!(m.key(Key::Home), Action::None);
        assert_eq!(m.key(Key::Enter), Action::Start(0));
        assert_eq!(m.key(Key::Char('1')), Action::Start(0));
        assert_eq!(m.key(Key::Char('7')), Action::None);
    }

    #[test]
    fn unavailable_entry_shows_reason() {
        let mut m = menu();
        assert_eq!(m.key(Key::Char('2')), Action::None);
        assert_eq!(m.selected(), 1);
        let mut t = Terminal::new(80, 30, 0);
        m.draw(&mut t);
        let text = screen_text(&t).join("\n");
        assert!(
            text.contains("SSH: łącze ssh jeszcze nieobsługiwane"),
            "{text}"
        );
    }

    #[test]
    fn countdown_starts_session_and_key_cancels_it() {
        let mut m = menu();
        m.start_countdown(0, 2);
        assert_eq!(m.tick_second(), Action::None);
        assert_eq!(m.tick_second(), Action::Start(0));

        let mut m = menu();
        m.start_countdown(0, 2);
        m.key(Key::Down);
        assert_eq!(m.tick_second(), Action::None);
        assert_eq!(m.tick_second(), Action::None);

        // Sesji z problemem nie da się uruchomić automatycznie.
        let mut m = menu();
        m.start_countdown(1, 1);
        assert_eq!(m.tick_second(), Action::None);
    }

    #[test]
    fn draws_list_title_and_help() {
        let mut m = menu();
        let mut t = Terminal::new(80, 30, 0);
        m.draw(&mut t);
        let lines = screen_text(&t);
        assert!(lines[0].starts_with(" ESPTerm"));
        assert!(
            lines[LIST_TOP].contains(" 1  Router"),
            "{}",
            lines[LIST_TOP]
        );
        assert!(lines[LIST_TOP].contains("UART 115200 8N1"));
        assert!(lines[LIST_TOP + 2].contains("zly.toml"));
        assert!(lines[29].contains("Enter uruchom"));
        assert!(lines.iter().all(|l| l.chars().count() == 80));
        assert_eq!(t.cursor(), None, "kursor ukryty");
    }

    #[test]
    fn edit_new_delete_settings() {
        let mut m = menu();
        assert_eq!(m.key(Key::Char('e')), Action::Edit(0));
        assert_eq!(m.key(Key::Char('N')), Action::New);
        assert_eq!(m.key(Key::Char('u')), Action::Settings);
        // usuwanie z potwierdzeniem
        assert_eq!(m.key(Key::Char('d')), Action::None);
        assert_eq!(m.key(Key::Char('x')), Action::None);
        assert_eq!(m.key(Key::Char('d')), Action::None);
        let mut t = Terminal::new(80, 30, 0);
        m.draw(&mut t);
        assert!(screen_text(&t).join("").contains("Usunąć sesję „Router”?"));
        assert_eq!(m.key(Key::Char('t')), Action::Delete(0));
        // pliku z błędem nie edytujemy, sesji wbudowanej nie usuwamy
        m.key(Key::End);
        assert_eq!(m.key(Key::Char('e')), Action::None);
        let mut fixed = Entry::new(&serial("Wbudowana"), None);
        fixed.fixed = true;
        let mut m = Menu::new("ESPTerm", vec![fixed]);
        assert_eq!(m.key(Key::Char('d')), Action::None);
        assert_eq!(m.key(Key::Char('t')), Action::None);
        assert_eq!(m.key(Key::Char('e')), Action::Edit(0));
    }

    #[test]
    fn long_list_scrolls() {
        let entries = (0..40)
            .map(|i| Entry::new(&serial(&format!("Sesja {i}")), None))
            .collect();
        let mut m = Menu::new("ESPTerm", entries);
        m.key(Key::End);
        let mut t = Terminal::new(80, 30, 0);
        m.draw(&mut t);
        let text = screen_text(&t).join("\n");
        assert!(text.contains("Sesja 39"));
        assert!(!text.contains("Sesja 0 "));
    }
}
