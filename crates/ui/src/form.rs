//! Ogólny edytor formularzy: lista pól „etykieta — wartość”.
//!
//! Sterowanie:
//! - ↑↓ wybór pola, ←→ zmiana wartości z listy (np. prędkość, parzystość),
//! - Enter: na polu tekstowym/liczbowym rozpoczyna edycję (Enter zatwierdza,
//!   Esc anuluje), na polu wyboru przechodzi do następnej wartości,
//! - zwykły znak od razu zaczyna wpisywanie nowej wartości, Delete czyści pole,
//! - F2 zapisuje, Esc wychodzi (przy zmianach pyta, czy zapisać).
//!
//! Treść formularza dostarcza [`Form`]; edytor zajmuje się klawiszami
//! i rysowaniem.

use std::fmt::Write as _;
use term_core::{Key, Terminal};

/// Rodzaj pola.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// Tekst wpisywany z klawiatury; `masked` pokazuje gwiazdki (hasła).
    Text { masked: bool },
    /// Liczba: wpisywana albo wybierana strzałkami z typowych wartości.
    Number,
    /// Wybór z listy (←→ albo Enter).
    Choice,
    /// Przycisk (Enter wykonuje akcję), np. „dodaj sieć”.
    Button,
    /// Nagłówek grupy pól, nie da się go wybrać.
    Header,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row<Id> {
    pub id: Id,
    pub label: String,
    pub value: String,
    pub kind: RowKind,
    /// Podpowiedź pokazywana pod listą, gdy pole jest wybrane.
    pub hint: String,
}

impl<Id> Row<Id> {
    pub fn new(id: Id, label: impl Into<String>, value: impl Into<String>, kind: RowKind) -> Self {
        Row {
            id,
            label: label.into(),
            value: value.into(),
            kind,
            hint: String::new(),
        }
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
}

/// Treść formularza.
pub trait Form {
    type Id: Copy + PartialEq;

    fn title(&self) -> String;
    /// Aktualne pola (lista może się zmieniać, np. po zmianie rodzaju łącza).
    fn rows(&self) -> Vec<Row<Self::Id>>;
    /// Następna (`forward`) albo poprzednia wartość z listy.
    fn cycle(&mut self, id: Self::Id, forward: bool);
    /// Ustawia wartość wpisaną z klawiatury. `Err` = komunikat dla użytkownika.
    fn set(&mut self, id: Self::Id, text: &str) -> Result<(), String>;
    /// Akcja przycisku.
    fn press(&mut self, _id: Self::Id) {}
    /// Błędy blokujące zapis; pole (jeśli znane) zostanie zaznaczone.
    fn check(&self) -> Vec<(Option<Self::Id>, String)>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorAction {
    None,
    /// Formularz jest poprawny i ma zostać zapisany.
    Save,
    /// Wyjście bez zapisu.
    Cancel,
}

pub struct Editor<F: Form> {
    pub form: F,
    selected: usize,
    top: usize,
    /// Wpisywana wartość (trwa edycja pola tekstowego).
    edit: Option<String>,
    changed: bool,
    /// Pytanie „zapisać zmiany?” po Esc.
    confirm_exit: bool,
    message: Option<String>,
    dirty: bool,
}

const LIST_TOP: usize = 3;
const BOTTOM_ROWS: usize = 5;
const LABEL_W: usize = 26;

impl<F: Form> Editor<F> {
    pub fn new(form: F) -> Self {
        let mut e = Editor {
            form,
            selected: 0,
            top: 0,
            edit: None,
            changed: false,
            confirm_exit: false,
            message: None,
            dirty: true,
        };
        e.fix_selection(true);
        e
    }

    /// Czy coś zmieniono od otwarcia.
    pub fn changed(&self) -> bool {
        self.changed
    }

    /// Komunikat (np. błąd zapisu na kartę).
    pub fn set_message(&mut self, message: Option<String>) {
        self.message = message;
        self.dirty = true;
    }

    pub fn selected_id(&self) -> Option<F::Id> {
        self.form.rows().get(self.selected).map(|r| r.id)
    }

    pub fn take_dirty(&mut self) -> bool {
        core::mem::replace(&mut self.dirty, false)
    }

    /// Przesuwa zaznaczenie z nagłówków na najbliższe pole.
    fn fix_selection(&mut self, down: bool) {
        let rows = self.form.rows();
        if rows.is_empty() {
            self.selected = 0;
            return;
        }
        self.selected = self.selected.min(rows.len() - 1);
        let selectable = |i: usize| rows[i].kind != RowKind::Header;
        if selectable(self.selected) {
            return;
        }
        let forward = (self.selected..rows.len()).find(|&i| selectable(i));
        let backward = (0..self.selected).rev().find(|&i| selectable(i));
        self.selected = if down {
            forward.or(backward)
        } else {
            backward.or(forward)
        }
        .unwrap_or(0);
    }

    fn move_by(&mut self, delta: isize) {
        let rows = self.form.rows();
        let mut i = self.selected as isize;
        loop {
            i += delta.signum();
            if i < 0 || i >= rows.len() as isize {
                return;
            }
            if rows[i as usize].kind != RowKind::Header {
                self.selected = i as usize;
                self.dirty = true;
                if delta.abs() <= 1 {
                    return;
                }
                // PgUp/PgDn: idź dalej o stronę.
                let start = self.selected as isize - delta.signum();
                if (i - start).abs() >= delta.abs() {
                    return;
                }
            }
        }
    }

    pub fn key(&mut self, key: Key) -> EditorAction {
        self.dirty = true;
        if self.confirm_exit {
            self.confirm_exit = false;
            return match key {
                Key::Char('t' | 'T') | Key::Enter | Key::F(2) => self.try_save(),
                Key::Char('n' | 'N') => EditorAction::Cancel,
                _ => {
                    self.message = None;
                    EditorAction::None
                }
            };
        }
        if let Some(buf) = &mut self.edit {
            match key {
                Key::Char(c) => buf.push(c),
                Key::Backspace => {
                    buf.pop();
                }
                Key::Enter | Key::Tab | Key::Up | Key::Down | Key::F(2) => {
                    let text = self.edit.take().unwrap();
                    if !self.commit(&text) {
                        self.edit = Some(text);
                        return EditorAction::None;
                    }
                    return match key {
                        Key::Up => {
                            self.move_by(-1);
                            EditorAction::None
                        }
                        Key::Down | Key::Tab => {
                            self.move_by(1);
                            EditorAction::None
                        }
                        Key::F(2) => self.try_save(),
                        _ => EditorAction::None,
                    };
                }
                Key::Escape => {
                    self.edit = None;
                    self.message = None;
                }
                _ => {}
            }
            return EditorAction::None;
        }

        let rows = self.form.rows();
        let Some(row) = rows.get(self.selected).cloned() else {
            return match key {
                Key::Escape => EditorAction::Cancel,
                _ => EditorAction::None,
            };
        };
        self.message = None;
        match key {
            Key::Up => self.move_by(-1),
            Key::Down | Key::Tab => self.move_by(1),
            Key::PageUp => self.move_by(-10),
            Key::PageDown => self.move_by(10),
            Key::Home => {
                self.selected = 0;
                self.fix_selection(true);
            }
            Key::End => {
                self.selected = rows.len().saturating_sub(1);
                self.fix_selection(false);
            }
            Key::Left | Key::Right => {
                if matches!(row.kind, RowKind::Choice | RowKind::Number) {
                    self.form.cycle(row.id, key == Key::Right);
                    self.changed = true;
                    self.fix_selection(true);
                }
            }
            Key::Enter => match row.kind {
                RowKind::Choice => {
                    self.form.cycle(row.id, true);
                    self.changed = true;
                    self.fix_selection(true);
                }
                RowKind::Text { masked: true } => self.edit = Some(String::new()),
                RowKind::Text { .. } | RowKind::Number => self.edit = Some(row.value.clone()),
                RowKind::Button => {
                    self.form.press(row.id);
                    self.changed = true;
                    self.fix_selection(true);
                }
                RowKind::Header => {}
            },
            Key::Char(c) => match row.kind {
                RowKind::Text { .. } | RowKind::Number => self.edit = Some(c.to_string()),
                // Spacja na polu wyboru działa jak Enter.
                RowKind::Choice if c == ' ' => {
                    self.form.cycle(row.id, true);
                    self.changed = true;
                }
                _ => {}
            },
            Key::Delete => {
                if matches!(row.kind, RowKind::Text { .. }) {
                    let _ = self.commit("");
                }
            }
            Key::F(2) => return self.try_save(),
            Key::Escape => {
                if !self.changed {
                    return EditorAction::Cancel;
                }
                self.confirm_exit = true;
            }
            _ => {}
        }
        EditorAction::None
    }

    /// Zapisuje wpisaną wartość do formularza. `false` = wartość odrzucona.
    fn commit(&mut self, text: &str) -> bool {
        let Some(id) = self.selected_id() else {
            return true;
        };
        match self.form.set(id, text.trim()) {
            Ok(()) => {
                self.changed = true;
                self.message = None;
                self.fix_selection(true);
                true
            }
            Err(e) => {
                self.message = Some(e);
                false
            }
        }
    }

    fn try_save(&mut self) -> EditorAction {
        let errors = self.form.check();
        match errors.first() {
            None => EditorAction::Save,
            Some((id, msg)) => {
                if let Some(id) = id {
                    if let Some(i) = self.form.rows().iter().position(|r| r.id == *id) {
                        self.selected = i;
                    }
                }
                self.message = Some(if errors.len() > 1 {
                    format!("{msg} (i {} inne błędy)", errors.len() - 1)
                } else {
                    msg.clone()
                });
                EditorAction::None
            }
        }
    }

    pub fn draw(&mut self, term: &mut Terminal) {
        let (cols, rows_n) = (term.cols(), term.rows());
        let rows = self.form.rows();
        let list_rows = rows_n.saturating_sub(LIST_TOP + BOTTOM_ROWS).max(1);
        if self.selected < self.top {
            // Pokaż też nagłówek grupy nad pierwszym polem.
            self.top = self.selected.saturating_sub(1);
        } else if self.selected >= self.top + list_rows {
            self.top = self.selected + 1 - list_rows;
        }

        let mut s = String::new();
        s.push_str("\x1b[0m\x1b[?25l\x1b[2J");
        goto(&mut s, 0, 0);
        s.push_str("\x1b[30;46m");
        s.push_str(&pad(&format!(" {}", self.form.title()), cols));
        s.push_str("\x1b[0m");

        let value_w = cols.saturating_sub(LABEL_W + 6);
        for (line, i) in (self.top..rows.len()).take(list_rows).enumerate() {
            let r = &rows[i];
            goto(&mut s, LIST_TOP + line, 2);
            if r.kind == RowKind::Header {
                s.push_str("\x1b[1;33m");
                s.push_str(&fit(&r.label, cols - 4));
                s.push_str("\x1b[0m");
                continue;
            }
            let selected = i == self.selected;
            let editing = selected && self.edit.is_some();
            let value = match (&self.edit, r.kind) {
                (Some(buf), RowKind::Text { masked: true }) if editing => {
                    format!("{}_", "*".repeat(buf.chars().count()))
                }
                (Some(buf), _) if editing => {
                    // Koniec tekstu (z kursorem) musi być widoczny.
                    let shown: String = {
                        let n = buf.chars().count();
                        let skip = (n + 1).saturating_sub(value_w);
                        buf.chars().skip(skip).collect()
                    };
                    format!("{shown}_")
                }
                (_, RowKind::Choice) if selected => format!("◄ {} ►", r.value),
                (_, RowKind::Button) => format!("[ {} ]", r.label),
                _ => r.value.clone(),
            };
            let label = if r.kind == RowKind::Button {
                String::new()
            } else {
                r.label.clone()
            };
            let style = match (selected, editing) {
                (true, true) => "\x1b[30;43m",
                (true, false) => "\x1b[30;46m",
                _ => "\x1b[37m",
            };
            s.push_str(style);
            s.push(' ');
            s.push_str(&pad(&label, LABEL_W));
            s.push(' ');
            s.push_str(&pad(&value, value_w));
            s.push_str("\x1b[0m");
        }
        if self.top > 0 {
            goto(&mut s, LIST_TOP - 1, cols - 4);
            s.push_str("\x1b[90m↑\x1b[0m");
        }
        if self.top + list_rows < rows.len() {
            goto(&mut s, LIST_TOP + list_rows, cols - 4);
            s.push_str("\x1b[90m↓\x1b[0m");
        }

        if let Some(r) = rows.get(self.selected) {
            if !r.hint.is_empty() {
                goto(&mut s, rows_n - 4, 2);
                s.push_str("\x1b[90m");
                s.push_str(&fit(&r.hint, cols - 4));
                s.push_str("\x1b[0m");
            }
        }
        if self.confirm_exit {
            goto(&mut s, rows_n - 3, 2);
            s.push_str("\x1b[1;33m");
            s.push_str(&fit(
                "Zapisać zmiany? T – tak, N – nie (porzuć), inny klawisz – wróć do edycji",
                cols - 4,
            ));
            s.push_str("\x1b[0m");
        } else if let Some(m) = &self.message {
            goto(&mut s, rows_n - 3, 2);
            s.push_str("\x1b[1;31m");
            s.push_str(&fit(m, cols - 4));
            s.push_str("\x1b[0m");
        }

        goto(&mut s, rows_n - 1, 0);
        s.push_str("\x1b[30;47m");
        let help = if self.edit.is_some() {
            " Wpisz wartość   Enter zatwierdź   Backspace usuń znak   Esc anuluj"
        } else {
            " ↑↓ pole   ←→ zmień   Enter edytuj   Del wyczyść   F2 zapisz   Esc wyjdź"
        };
        s.push_str(&pad(help, cols));
        s.push_str("\x1b[0m");
        term.feed(s.as_bytes());
    }
}

pub(crate) fn goto(s: &mut String, row: usize, col: usize) {
    let _ = write!(s, "\x1b[{};{}H", row + 1, col + 1);
}

/// Przycina tekst do `w` znaków (z „…” na końcu, gdy za długi).
pub(crate) fn fit(text: &str, w: usize) -> String {
    if text.chars().count() <= w {
        text.to_string()
    } else if w == 0 {
        String::new()
    } else {
        let mut t: String = text.chars().take(w - 1).collect();
        t.push('…');
        t
    }
}

/// Przycina albo dopełnia spacjami do dokładnie `w` znaków.
pub(crate) fn pad(text: &str, w: usize) -> String {
    let mut t = fit(text, w);
    let n = t.chars().count();
    t.extend(std::iter::repeat_n(' ', w - n));
    t
}
