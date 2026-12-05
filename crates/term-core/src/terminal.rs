//! Emulator terminala: podzbiór VT100/VT220/xterm wystarczający dla powłoki,
//! `vim`, `htop`, `mc`, `tmux` i typowych urządzeń z portem szeregowym.
//!
//! Do parsowania służy crate `vte` (ten sam co w Alacritty), a tutaj jest
//! tylko interpretacja sekwencji.

use crate::cell::{rgb_to_256, Attrs, Cell, Color};
use crate::encoding::Encoding;
use crate::grid::Grid;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use vte::{Params, Parser, Perform};

/// Tryby terminala ustawiane sekwencjami sterującymi.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modes {
    /// DECAWM: zawijanie wierszy na prawej krawędzi.
    pub autowrap: bool,
    /// DECOM: pozycje kursora liczone względem obszaru przewijania.
    pub origin: bool,
    /// IRM: tryb wstawiania.
    pub insert: bool,
    /// LNM: LF działa także jak CR.
    pub newline: bool,
    /// DECTCEM: kursor widoczny.
    pub cursor_visible: bool,
    /// DECCKM: strzałki wysyłają `ESC O x` zamiast `ESC [ x`.
    pub app_cursor: bool,
    /// DECKPAM: klawiatura numeryczna w trybie aplikacji.
    pub app_keypad: bool,
    /// DECSCNM: odwrócone kolory całego ekranu.
    pub reverse_video: bool,
    /// Tryb „bracketed paste” (xterm 2004).
    pub bracketed_paste: bool,
    /// Ustawienie sesji, nie sekwencja: odebrany LF działa jak CR+LF
    /// (dla urządzeń, które wysyłają same LF).
    pub implicit_cr: bool,
}

impl Default for Modes {
    fn default() -> Self {
        Modes {
            autowrap: true,
            origin: false,
            insert: false,
            newline: false,
            cursor_visible: true,
            app_cursor: false,
            app_keypad: false,
            reverse_video: false,
            bracketed_paste: false,
            implicit_cr: false,
        }
    }
}

/// Kształt kursora (DECSCUSR).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorStyle {
    #[default]
    BlinkingBlock,
    SteadyBlock,
    BlinkingUnderline,
    SteadyUnderline,
    BlinkingBar,
    SteadyBar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Charset {
    Ascii,
    /// Znaki semigraficzne DEC (`ESC ( 0`), używane m.in. przez `mc` i ncurses.
    DecSpecial,
    /// Wariant brytyjski: `#` zamienia się w `£`.
    Uk,
}

#[derive(Clone, Copy, Debug)]
struct SavedCursor {
    row: usize,
    col: usize,
    pending_wrap: bool,
    pen: Cell,
    origin: bool,
    charsets: [Charset; 2],
    gl: usize,
}

/// Stan ekranu: implementuje `vte::Perform`.
struct Screen {
    grid: Grid,
    /// Nieaktywny ekran: główny, gdy aktywny jest alternatywny.
    inactive: Option<Grid>,
    alt_active: bool,
    row: usize,
    col: usize,
    /// Kursor stoi za ostatnią kolumną: następny znak zawinie wiersz.
    pending_wrap: bool,
    pen: Cell,
    top: usize,
    bottom: usize,
    modes: Modes,
    cursor_style: CursorStyle,
    tabs: Vec<bool>,
    charsets: [Charset; 2],
    gl: usize,
    saved: Option<SavedCursor>,
    last_char: Option<char>,
    response: Vec<u8>,
    title: String,
    title_changed: bool,
    bell: bool,
}

const MAX_TITLE: usize = 80;

impl Screen {
    fn new(cols: usize, rows: usize, scrollback: usize) -> Self {
        Screen {
            grid: Grid::new(cols, rows, scrollback),
            inactive: None,
            alt_active: false,
            row: 0,
            col: 0,
            pending_wrap: false,
            pen: Cell::BLANK,
            top: 0,
            bottom: rows - 1,
            modes: Modes::default(),
            cursor_style: CursorStyle::default(),
            tabs: default_tabs(cols),
            charsets: [Charset::Ascii; 2],
            gl: 0,
            saved: None,
            last_char: None,
            response: Vec::new(),
            title: String::new(),
            title_changed: false,
            bell: false,
        }
    }

    #[inline]
    fn cols(&self) -> usize {
        self.grid.cols()
    }
    #[inline]
    fn rows(&self) -> usize {
        self.grid.rows()
    }

    /// Pusta komórka z tłem pióra (xterm: background color erase).
    #[inline]
    fn blank(&self) -> Cell {
        Cell::blank_with(&self.pen)
    }

    // ----- ruch kursora -----

    fn goto(&mut self, row: usize, col: usize) {
        self.row = row.min(self.rows() - 1);
        self.col = col.min(self.cols() - 1);
        self.pending_wrap = false;
    }

    /// CUP/HVP/VPA: wiersz liczony od 0, w trybie DECOM względem obszaru przewijania.
    fn goto_origin(&mut self, row: usize, col: usize) {
        if self.modes.origin {
            let r = (self.top + row).min(self.bottom);
            self.goto(r, col);
        } else {
            self.goto(row, col);
        }
    }

    fn cursor_up(&mut self, n: usize) {
        let min = if self.row >= self.top { self.top } else { 0 };
        let r = self.row.saturating_sub(n).max(min);
        self.goto(r, self.col);
    }

    fn cursor_down(&mut self, n: usize) {
        let max = if self.row <= self.bottom {
            self.bottom
        } else {
            self.rows() - 1
        };
        let r = (self.row + n).min(max);
        self.goto(r, self.col);
    }

    fn scroll_up(&mut self, n: usize) {
        let save = !self.alt_active && self.top == 0;
        let fill = self.blank();
        self.grid.scroll_up(self.top, self.bottom, n, fill, save);
    }

    fn scroll_down(&mut self, n: usize) {
        let fill = self.blank();
        self.grid.scroll_down(self.top, self.bottom, n, fill);
    }

    fn linefeed(&mut self) {
        if self.row == self.bottom {
            self.scroll_up(1);
        } else if self.row + 1 < self.rows() {
            self.row += 1;
        }
        self.pending_wrap = false;
    }

    fn reverse_index(&mut self) {
        if self.row == self.top {
            self.scroll_down(1);
        } else if self.row > 0 {
            self.row -= 1;
        }
        self.pending_wrap = false;
    }

    fn tab_forward(&mut self, n: usize) {
        for _ in 0..n {
            let next = (self.col + 1..self.cols()).find(|&c| self.tabs[c]);
            self.col = next.unwrap_or(self.cols() - 1);
        }
        self.pending_wrap = false;
    }

    fn tab_backward(&mut self, n: usize) {
        for _ in 0..n {
            self.col = (0..self.col).rev().find(|&c| self.tabs[c]).unwrap_or(0);
        }
        self.pending_wrap = false;
    }

    fn save_cursor(&mut self) {
        self.saved = Some(SavedCursor {
            row: self.row,
            col: self.col,
            pending_wrap: self.pending_wrap,
            pen: self.pen,
            origin: self.modes.origin,
            charsets: self.charsets,
            gl: self.gl,
        });
    }

    fn restore_cursor(&mut self) {
        match self.saved {
            Some(s) => {
                self.pen = s.pen;
                self.modes.origin = s.origin;
                self.charsets = s.charsets;
                self.gl = s.gl;
                self.goto(s.row, s.col);
                self.pending_wrap = s.pending_wrap && self.col == self.cols() - 1;
            }
            None => {
                self.pen = Cell::BLANK;
                self.modes.origin = false;
                self.goto(0, 0);
            }
        }
    }

    // ----- ekran alternatywny -----

    fn enter_alt(&mut self) {
        if self.alt_active {
            return;
        }
        let alt = Grid::new(self.cols(), self.rows(), 0);
        let primary = core::mem::replace(&mut self.grid, alt);
        self.inactive = Some(primary);
        self.alt_active = true;
        self.grid.mark_all_dirty();
    }

    fn leave_alt(&mut self) {
        if let Some(primary) = self.inactive.take() {
            // Ekran alternatywny jest zwalniany, żeby oddać RAM.
            self.grid = primary;
            self.alt_active = false;
            self.grid.mark_all_dirty();
        }
    }

    // ----- kasowanie i edycja -----

    fn erase_display(&mut self, mode: u16) {
        let fill = self.blank();
        let (rows, cols) = (self.rows(), self.cols());
        match mode {
            0 => {
                self.grid.fill(self.row, self.col, cols, fill);
                for r in self.row + 1..rows {
                    self.grid.fill(r, 0, cols, fill);
                }
            }
            1 => {
                for r in 0..self.row {
                    self.grid.fill(r, 0, cols, fill);
                }
                self.grid.fill(self.row, 0, self.col + 1, fill);
            }
            2 => self.grid.clear(fill),
            3 => self.grid.clear_scrollback(),
            _ => {}
        }
    }

    fn erase_line(&mut self, mode: u16) {
        let fill = self.blank();
        let cols = self.cols();
        match mode {
            0 => self.grid.fill(self.row, self.col, cols, fill),
            1 => self.grid.fill(self.row, 0, self.col + 1, fill),
            2 => self.grid.fill(self.row, 0, cols, fill),
            _ => {}
        }
    }

    fn insert_chars(&mut self, n: usize) {
        let (col, cols, fill) = (self.col, self.cols(), self.blank());
        let n = n.min(cols - col);
        let line = self.grid.line_mut(self.row);
        line.copy_within(col..cols - n, col + n);
        line[col..col + n].fill(fill);
        self.pending_wrap = false;
    }

    fn delete_chars(&mut self, n: usize) {
        let (col, cols, fill) = (self.col, self.cols(), self.blank());
        let n = n.min(cols - col);
        let line = self.grid.line_mut(self.row);
        line.copy_within(col + n..cols, col);
        line[cols - n..].fill(fill);
        self.pending_wrap = false;
    }

    fn insert_lines(&mut self, n: usize) {
        if (self.top..=self.bottom).contains(&self.row) {
            let fill = self.blank();
            self.grid.scroll_down(self.row, self.bottom, n, fill);
            self.goto(self.row, 0);
        }
    }

    fn delete_lines(&mut self, n: usize) {
        if (self.top..=self.bottom).contains(&self.row) {
            let fill = self.blank();
            self.grid.scroll_up(self.row, self.bottom, n, fill, false);
            self.goto(self.row, 0);
        }
    }

    fn set_margins(&mut self, top: usize, bottom: usize) {
        if top < bottom && bottom < self.rows() {
            self.top = top;
            self.bottom = bottom;
            self.goto_origin(0, 0);
        }
    }

    fn respond(&mut self, s: &str) {
        self.response.extend_from_slice(s.as_bytes());
    }

    // ----- znaki -----

    fn map_charset(&self, c: char) -> char {
        match self.charsets[self.gl] {
            Charset::Ascii => c,
            Charset::Uk => {
                if c == '#' {
                    '£'
                } else {
                    c
                }
            }
            Charset::DecSpecial => dec_special(c),
        }
    }

    fn put_char(&mut self, c: char) {
        if self.pending_wrap {
            if self.modes.autowrap {
                self.col = 0;
                self.linefeed();
            }
            self.pending_wrap = false;
        }
        let cols = self.cols();
        if self.modes.insert && self.col + 1 < cols {
            let col = self.col;
            self.grid
                .line_mut(self.row)
                .copy_within(col..cols - 1, col + 1);
        }
        let mut cell = self.pen;
        cell.ch = c;
        self.grid.line_mut(self.row)[self.col] = cell;
        self.last_char = Some(c);
        if self.col + 1 >= cols {
            if self.modes.autowrap {
                self.pending_wrap = true;
            }
        } else {
            self.col += 1;
        }
    }

    // ----- SGR (kolory i atrybuty) -----

    fn sgr(&mut self, params: &Params) {
        if params.is_empty() {
            self.reset_pen();
            return;
        }
        let mut it = params.iter();
        while let Some(group) = it.next() {
            let a = &mut self.pen.attrs;
            match group[0] {
                0 => self.reset_pen(),
                1 => a.set(Attrs::BOLD, true),
                2 => a.set(Attrs::DIM, true),
                3 => a.set(Attrs::ITALIC, true),
                4 => a.set(Attrs::UNDERLINE, group.get(1) != Some(&0)),
                5 | 6 => a.set(Attrs::BLINK, true),
                7 => a.set(Attrs::REVERSE, true),
                8 => a.set(Attrs::HIDDEN, true),
                9 => a.set(Attrs::STRIKE, true),
                21 => a.set(Attrs::UNDERLINE, true),
                22 => {
                    a.set(Attrs::BOLD, false);
                    a.set(Attrs::DIM, false);
                }
                23 => a.set(Attrs::ITALIC, false),
                24 => a.set(Attrs::UNDERLINE, false),
                25 => a.set(Attrs::BLINK, false),
                27 => a.set(Attrs::REVERSE, false),
                28 => a.set(Attrs::HIDDEN, false),
                29 => a.set(Attrs::STRIKE, false),
                n @ 30..=37 => self.set_fg((n - 30) as Color),
                38 => {
                    if let Some(c) = ext_color(group, &mut it) {
                        self.set_fg(c)
                    }
                }
                39 => self.pen.attrs.set(Attrs::DEFAULT_FG, true),
                n @ 40..=47 => self.set_bg((n - 40) as Color),
                48 => {
                    if let Some(c) = ext_color(group, &mut it) {
                        self.set_bg(c)
                    }
                }
                49 => self.pen.attrs.set(Attrs::DEFAULT_BG, true),
                n @ 90..=97 => self.set_fg((n - 90 + 8) as Color),
                n @ 100..=107 => self.set_bg((n - 100 + 8) as Color),
                _ => {}
            }
        }
    }

    fn reset_pen(&mut self) {
        self.pen = Cell::BLANK;
    }
    fn set_fg(&mut self, c: Color) {
        self.pen.fg = c;
        self.pen.attrs.set(Attrs::DEFAULT_FG, false);
    }
    fn set_bg(&mut self, c: Color) {
        self.pen.bg = c;
        self.pen.attrs.set(Attrs::DEFAULT_BG, false);
    }

    // ----- tryby -----

    fn set_modes(&mut self, params: &Params, private: bool, on: bool) {
        for group in params.iter() {
            let m = group[0];
            if private {
                match m {
                    1 => self.modes.app_cursor = on,
                    5 => {
                        self.modes.reverse_video = on;
                        self.grid.mark_all_dirty();
                    }
                    6 => {
                        self.modes.origin = on;
                        self.goto_origin(0, 0);
                    }
                    7 => self.modes.autowrap = on,
                    12 => {
                        self.cursor_style = match (self.cursor_style, on) {
                            (CursorStyle::SteadyBlock | CursorStyle::BlinkingBlock, true) => {
                                CursorStyle::BlinkingBlock
                            }
                            (CursorStyle::SteadyBlock | CursorStyle::BlinkingBlock, false) => {
                                CursorStyle::SteadyBlock
                            }
                            (s, _) => s,
                        }
                    }
                    25 => self.modes.cursor_visible = on,
                    47 | 1047 => {
                        if on {
                            self.enter_alt()
                        } else {
                            self.leave_alt()
                        }
                    }
                    1048 => {
                        if on {
                            self.save_cursor()
                        } else {
                            self.restore_cursor()
                        }
                    }
                    1049 => {
                        if on {
                            self.save_cursor();
                            self.enter_alt();
                        } else {
                            self.leave_alt();
                            self.restore_cursor();
                        }
                    }
                    2004 => self.modes.bracketed_paste = on,
                    _ => {}
                }
            } else {
                match m {
                    4 => self.modes.insert = on,
                    20 => self.modes.newline = on,
                    _ => {}
                }
            }
        }
    }

    fn soft_reset(&mut self) {
        let implicit_cr = self.modes.implicit_cr;
        self.modes = Modes {
            implicit_cr,
            ..Modes::default()
        };
        self.pen = Cell::BLANK;
        self.top = 0;
        self.bottom = self.rows() - 1;
        self.charsets = [Charset::Ascii; 2];
        self.gl = 0;
        self.saved = None;
        self.pending_wrap = false;
    }

    fn full_reset(&mut self) {
        self.leave_alt();
        self.soft_reset();
        self.cursor_style = CursorStyle::default();
        self.tabs = default_tabs(self.cols());
        self.grid.clear(Cell::BLANK);
        self.grid.clear_scrollback();
        self.goto(0, 0);
        self.last_char = None;
        self.title.clear();
        self.title_changed = true;
    }

    fn resize(&mut self, cols: usize, rows: usize) {
        self.grid.resize(cols, rows);
        if let Some(g) = self.inactive.as_mut() {
            g.resize(cols, rows);
        }
        self.tabs = default_tabs(cols);
        self.top = 0;
        self.bottom = rows - 1;
        self.goto(self.row, self.col);
    }
}

/// Argument CSI liczony od 1: brak i 0 oznaczają wartość domyślną.
fn arg(params: &Params, i: usize, default: u16) -> usize {
    match params.iter().nth(i).and_then(|g| g.first().copied()) {
        None | Some(0) => default as usize,
        Some(v) => v as usize,
    }
}

/// Argument, dla którego 0 jest poprawną wartością (np. ED/EL).
fn arg0(params: &Params, i: usize) -> u16 {
    params
        .iter()
        .nth(i)
        .and_then(|g| g.first().copied())
        .unwrap_or(0)
}

/// Kolor rozszerzony z SGR 38/48. Obsługuje zapis z dwukropkami
/// (`38:5:n`, `38:2::r:g:b`) i ze średnikami (`38;5;n`, `38;2;r;g;b`).
fn ext_color<'a>(group: &[u16], rest: &mut impl Iterator<Item = &'a [u16]>) -> Option<Color> {
    let clamp = |v: u16| v.min(255) as u8;
    if group.len() > 1 {
        return match group[1] {
            5 => group.get(2).map(|&v| clamp(v)),
            2 if group.len() >= 6 => Some(rgb_to_256(
                clamp(group[3]),
                clamp(group[4]),
                clamp(group[5]),
            )),
            2 if group.len() == 5 => Some(rgb_to_256(
                clamp(group[2]),
                clamp(group[3]),
                clamp(group[4]),
            )),
            _ => None,
        };
    }
    let mut next = || rest.next().map(|g| g[0]);
    match next()? {
        5 => next().map(clamp),
        2 => {
            let (r, g, b) = (next()?, next()?, next()?);
            Some(rgb_to_256(clamp(r), clamp(g), clamp(b)))
        }
        _ => None,
    }
}

fn default_tabs(cols: usize) -> Vec<bool> {
    let mut t = vec![false; cols];
    for i in (8..cols).step_by(8) {
        t[i] = true;
    }
    t
}

/// Znaki o zerowej szerokości (akcenty łączone, selektory wariantów).
/// Bez fontów z akcentami łączonymi są po prostu pomijane.
fn is_zero_width(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x200B..=0x200F |
        0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xFEFF)
}

fn dec_special(c: char) -> char {
    match c {
        '_' => '\u{00A0}',
        '`' => '◆',
        'a' => '▒',
        'b' => '␉',
        'c' => '␌',
        'd' => '␍',
        'e' => '␊',
        'f' => '°',
        'g' => '±',
        'h' => '␤',
        'i' => '␋',
        'j' => '┘',
        'k' => '┐',
        'l' => '┌',
        'm' => '└',
        'n' => '┼',
        'o' => '⎺',
        'p' => '⎻',
        'q' => '─',
        'r' => '⎼',
        's' => '⎽',
        't' => '├',
        'u' => '┤',
        'v' => '┴',
        'w' => '┬',
        'x' => '│',
        'y' => '≤',
        'z' => '≥',
        '{' => 'π',
        '|' => '≠',
        '}' => '£',
        '~' => '·',
        c => c,
    }
}

impl Perform for Screen {
    fn print(&mut self, c: char) {
        let c = self.map_charset(c);
        if is_zero_width(c) {
            return;
        }
        self.put_char(c);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x07 => self.bell = true,
            0x08 => {
                self.pending_wrap = false;
                self.col = self.col.saturating_sub(1);
            }
            0x09 => self.tab_forward(1),
            0x0A..=0x0C => {
                self.linefeed();
                if self.modes.newline || self.modes.implicit_cr {
                    self.col = 0;
                }
            }
            0x0D => {
                self.col = 0;
                self.pending_wrap = false;
            }
            0x0E => self.gl = 1,
            0x0F => self.gl = 0,
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &Params, intermediates: &[u8], ignore: bool, action: char) {
        if ignore {
            return;
        }
        let p = |i, d| arg(params, i, d);
        match (intermediates, action) {
            ([], 'A') => self.cursor_up(p(0, 1)),
            ([], 'B') | ([], 'e') => self.cursor_down(p(0, 1)),
            ([], 'C') | ([], 'a') => self.goto(self.row, self.col + p(0, 1)),
            ([], 'D') => self.goto(self.row, self.col.saturating_sub(p(0, 1))),
            ([], 'E') => {
                self.cursor_down(p(0, 1));
                self.col = 0;
            }
            ([], 'F') => {
                self.cursor_up(p(0, 1));
                self.col = 0;
            }
            ([], 'G') | ([], '`') => self.goto(self.row, p(0, 1) - 1),
            ([], 'H') | ([], 'f') => self.goto_origin(p(0, 1) - 1, p(1, 1) - 1),
            ([], 'd') => {
                let col = self.col;
                self.goto_origin(p(0, 1) - 1, col)
            }
            ([], 'I') => self.tab_forward(p(0, 1)),
            ([], 'Z') => self.tab_backward(p(0, 1)),
            ([], 'J') | ([b'?'], 'J') => self.erase_display(arg0(params, 0)),
            ([], 'K') | ([b'?'], 'K') => self.erase_line(arg0(params, 0)),
            ([], 'L') => self.insert_lines(p(0, 1)),
            ([], 'M') => self.delete_lines(p(0, 1)),
            ([], '@') => self.insert_chars(p(0, 1)),
            ([], 'P') => self.delete_chars(p(0, 1)),
            ([], 'X') => {
                let (n, fill) = (p(0, 1), self.blank());
                self.grid.fill(self.row, self.col, self.col + n, fill);
                self.pending_wrap = false;
            }
            ([], 'S') => self.scroll_up(p(0, 1)),
            // `CSI ... T` z wieloma parametrami to śledzenie myszy, nie SD.
            ([], 'T') if params.len() <= 1 => self.scroll_down(p(0, 1)),
            ([], 'b') => {
                if let Some(c) = self.last_char {
                    for _ in 0..p(0, 1).min(self.cols() * self.rows()) {
                        self.put_char(c);
                    }
                }
            }
            ([], 'r') => {
                let rows = self.rows() as u16;
                self.set_margins(p(0, 1) - 1, p(1, rows) - 1);
            }
            ([], 'm') => self.sgr(params),
            ([], 'h') => self.set_modes(params, false, true),
            ([], 'l') => self.set_modes(params, false, false),
            ([b'?'], 'h') => self.set_modes(params, true, true),
            ([b'?'], 'l') => self.set_modes(params, true, false),
            ([], 'n') => match arg0(params, 0) {
                5 => self.respond("\x1b[0n"),
                6 => {
                    let row = if self.modes.origin {
                        self.row - self.top
                    } else {
                        self.row
                    };
                    let s = format!("\x1b[{};{}R", row + 1, self.col + 1);
                    self.respond(&s);
                }
                _ => {}
            },
            ([], 'c') if arg0(params, 0) == 0 => self.respond("\x1b[?1;2c"),
            ([b'>'], 'c') if arg0(params, 0) == 0 => self.respond("\x1b[>0;10;0c"),
            ([], 'g') => match arg0(params, 0) {
                0 => self.tabs[self.col] = false,
                3 => self.tabs.fill(false),
                _ => {}
            },
            ([], 's') => self.save_cursor(),
            ([], 'u') => self.restore_cursor(),
            ([b' '], 'q') => {
                self.cursor_style = match arg0(params, 0) {
                    2 => CursorStyle::SteadyBlock,
                    3 => CursorStyle::BlinkingUnderline,
                    4 => CursorStyle::SteadyUnderline,
                    5 => CursorStyle::BlinkingBar,
                    6 => CursorStyle::SteadyBar,
                    _ => CursorStyle::BlinkingBlock,
                }
            }
            ([b'!'], 'p') => self.soft_reset(),
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], ignore: bool, byte: u8) {
        if ignore {
            return;
        }
        match (intermediates, byte) {
            ([], b'7') => self.save_cursor(),
            ([], b'8') => self.restore_cursor(),
            ([b'#'], b'8') => {
                let e = Cell {
                    ch: 'E',
                    ..Cell::BLANK
                };
                self.grid.clear(e);
                self.top = 0;
                self.bottom = self.rows() - 1;
                self.goto(0, 0);
            }
            ([], b'D') => self.linefeed(),
            ([], b'E') => {
                self.col = 0;
                self.linefeed();
            }
            ([], b'M') => self.reverse_index(),
            ([], b'H') => self.tabs[self.col] = true,
            ([], b'c') => self.full_reset(),
            ([], b'=') => self.modes.app_keypad = true,
            ([], b'>') => self.modes.app_keypad = false,
            ([b'('], c) | ([b')'], c) => {
                let set = match c {
                    b'0' => Charset::DecSpecial,
                    b'A' => Charset::Uk,
                    _ => Charset::Ascii,
                };
                let slot = if intermediates[0] == b'(' { 0 } else { 1 };
                self.charsets[slot] = set;
            }
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]], _bell_terminated: bool) {
        if let [kind, text, ..] = params {
            if *kind == b"0" || *kind == b"2" {
                self.title.clear();
                let s = String::from_utf8_lossy(text);
                self.title
                    .extend(s.chars().filter(|c| !c.is_control()).take(MAX_TITLE));
                self.title_changed = true;
            }
        }
    }
}

/// Emulator terminala: parser i stan ekranu.
pub struct Terminal {
    parser: Parser,
    screen: Screen,
    encoding: Encoding,
    view_offset: usize,
}

impl Terminal {
    /// Tworzy terminal `cols`×`rows` z historią `scrollback` wierszy.
    pub fn new(cols: usize, rows: usize, scrollback: usize) -> Self {
        Terminal {
            parser: Parser::new(),
            screen: Screen::new(cols, rows, scrollback),
            encoding: Encoding::Utf8,
            view_offset: 0,
        }
    }

    pub fn cols(&self) -> usize {
        self.screen.cols()
    }
    pub fn rows(&self) -> usize {
        self.screen.rows()
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }
    pub fn set_encoding(&mut self, enc: Encoding) {
        self.encoding = enc;
    }
    pub fn set_implicit_cr(&mut self, on: bool) {
        self.screen.modes.implicit_cr = on;
    }

    /// Przetwarza bajty odebrane z łącza.
    pub fn feed(&mut self, bytes: &[u8]) {
        match self.encoding {
            Encoding::Utf8 => self.parser.advance(&mut self.screen, bytes),
            Encoding::Legacy(cp) => {
                // Bajty ≥ 0x80 tłumaczymy na UTF-8, a resztę przekazujemy do vte.
                let mut buf = [0u8; 256];
                let mut n = 0;
                for &b in bytes {
                    if n + 4 > buf.len() {
                        self.parser.advance(&mut self.screen, &buf[..n]);
                        n = 0;
                    }
                    if b < 0x80 {
                        buf[n] = b;
                        n += 1;
                    } else if let Some(c) = cp.decode(b) {
                        n += c.encode_utf8(&mut buf[n..]).len();
                    }
                }
                self.parser.advance(&mut self.screen, &buf[..n]);
            }
        }
    }

    /// Aktywna siatka (główna albo alternatywna).
    pub fn grid(&self) -> &Grid {
        &self.screen.grid
    }

    /// Wiersz do wyświetlenia z uwzględnieniem przewinięcia historii.
    pub fn view_line(&self, row: usize) -> &[Cell] {
        self.screen.grid.view_line(row, self.view_offset)
    }

    /// Zwraca, czy wiersz trzeba przerysować, i zeruje flagę.
    pub fn take_dirty(&mut self, row: usize) -> bool {
        self.screen.grid.take_dirty(row)
    }

    pub fn mark_all_dirty(&mut self) {
        self.screen.grid.mark_all_dirty();
    }

    /// Pozycja kursora (wiersz, kolumna) do narysowania. `None`, gdy kursor
    /// jest ukryty albo widok jest przewinięty w historię.
    pub fn cursor(&self) -> Option<(usize, usize)> {
        (self.screen.modes.cursor_visible && self.view_offset == 0)
            .then_some((self.screen.row, self.screen.col))
    }

    pub fn cursor_style(&self) -> CursorStyle {
        self.screen.cursor_style
    }

    pub fn modes(&self) -> &Modes {
        &self.screen.modes
    }

    /// Odpowiedzi terminala (DSR, DA) do odesłania na łącze.
    pub fn take_response(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.screen.response)
    }

    /// Nowy tytuł okna, jeśli zmienił się od ostatniego wywołania.
    pub fn take_title(&mut self) -> Option<&str> {
        if core::mem::replace(&mut self.screen.title_changed, false) {
            Some(&self.screen.title)
        } else {
            None
        }
    }

    pub fn take_bell(&mut self) -> bool {
        core::mem::replace(&mut self.screen.bell, false)
    }

    /// Przewija widok historii: wartości dodatnie w górę, ujemne w dół.
    pub fn scroll_view(&mut self, delta: isize) {
        let max = if self.screen.alt_active {
            0
        } else {
            self.screen.grid.scrollback_len()
        };
        let new = (self.view_offset as isize + delta).clamp(0, max as isize) as usize;
        if new != self.view_offset {
            self.view_offset = new;
            self.screen.grid.mark_all_dirty();
        }
    }

    pub fn view_offset(&self) -> usize {
        self.view_offset
    }

    /// Wraca z historii do bieżącego ekranu (np. po naciśnięciu klawisza).
    pub fn reset_view(&mut self) {
        self.scroll_view(-(self.view_offset as isize));
    }

    pub fn reset(&mut self) {
        self.parser = Parser::new();
        self.screen.full_reset();
        self.view_offset = 0;
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        self.screen.resize(cols, rows);
        self.view_offset = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::Codepage;
    use std::string::{String, ToString};

    fn term(cols: usize, rows: usize) -> Terminal {
        Terminal::new(cols, rows, 100)
    }

    fn text(t: &Terminal, row: usize) -> String {
        t.view_line(row)
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_string()
    }

    fn screen(t: &Terminal) -> std::vec::Vec<String> {
        (0..t.rows()).map(|r| text(t, r)).collect()
    }

    #[test]
    fn plain_text_and_newlines() {
        let mut t = term(10, 3);
        t.feed(b"abc\r\ndef");
        assert_eq!(screen(&t), ["abc", "def", ""]);
        assert_eq!(t.cursor(), Some((1, 3)));
    }

    #[test]
    fn utf8_polish_split_across_reads() {
        let mut t = term(10, 2);
        let s = "zażółć".as_bytes();
        for chunk in s.chunks(1) {
            t.feed(chunk);
        }
        assert_eq!(text(&t, 0), "zażółć");
    }

    #[test]
    fn legacy_cp852() {
        let mut t = term(10, 2);
        t.set_encoding(Encoding::Legacy(Codepage::Cp852));
        t.feed(&[b'k', 0xA5, b't']); // "kąt"
        assert_eq!(text(&t, 0), "kąt");
    }

    #[test]
    fn autowrap_with_pending_wrap() {
        let mut t = term(4, 3);
        t.feed(b"abcd");
        assert_eq!(t.cursor(), Some((0, 3)));
        t.feed(b"e");
        assert_eq!(screen(&t), ["abcd", "e", ""]);
    }

    #[test]
    fn scrolling_fills_history() {
        let mut t = term(5, 2);
        t.feed(b"1\r\n2\r\n3");
        assert_eq!(screen(&t), ["2", "3"]);
        t.scroll_view(1);
        assert_eq!(screen(&t), ["1", "2"]);
        assert_eq!(t.cursor(), None);
        t.reset_view();
        assert_eq!(screen(&t), ["2", "3"]);
    }

    #[test]
    fn cup_and_erase() {
        let mut t = term(5, 3);
        t.feed(b"aaaaa\r\nbbbbb\r\nccccc");
        t.feed(b"\x1b[2;3H\x1b[K");
        assert_eq!(screen(&t), ["aaaaa", "bb", "ccccc"]);
        t.feed(b"\x1b[1J");
        assert_eq!(screen(&t), ["", "", "ccccc"]);
        t.feed(b"\x1b[2J");
        assert_eq!(screen(&t), ["", "", ""]);
    }

    #[test]
    fn sgr_colors() {
        let mut t = term(10, 1);
        t.feed(b"\x1b[1;31mA\x1b[38;5;200mB\x1b[38:2::255:0:0mC\x1b[48;2;0;0;255mD\x1b[0mE");
        let l = t.view_line(0);
        assert!(l[0].attrs.has(Attrs::BOLD));
        assert_eq!(l[0].fg, 1);
        assert_eq!(l[1].fg, 200);
        assert_eq!(l[2].fg, 196);
        assert_eq!(l[3].bg, 21);
        assert!(!l[3].attrs.has(Attrs::DEFAULT_BG));
        assert_eq!(l[4].attrs, Attrs::empty());
    }

    #[test]
    fn scroll_region_and_insert_delete_lines() {
        let mut t = term(3, 4);
        t.feed(b"a\r\nb\r\nc\r\nd");
        t.feed(b"\x1b[2;3r"); // obszar: wiersze 2–3
        t.feed(b"\x1b[3;1H\n"); // LF na dolnej krawędzi obszaru
        assert_eq!(screen(&t), ["a", "c", "", "d"]);
        t.feed(b"\x1b[2;1H\x1b[L");
        assert_eq!(screen(&t), ["a", "", "c", "d"]);
        t.feed(b"\x1b[M");
        assert_eq!(screen(&t), ["a", "c", "", "d"]);
    }

    #[test]
    fn insert_delete_chars() {
        let mut t = term(6, 1);
        t.feed(b"abcdef\x1b[1;2H\x1b[2@");
        assert_eq!(text(&t, 0), "a  bcd");
        t.feed(b"\x1b[3P");
        assert_eq!(text(&t, 0), "acd");
    }

    #[test]
    fn alternate_screen_restores_primary() {
        let mut t = term(5, 2);
        t.feed(b"main");
        t.feed(b"\x1b[?1049h\x1b[Halt");
        assert_eq!(screen(&t), ["alt", ""]);
        t.feed(b"\x1b[?1049l");
        assert_eq!(screen(&t), ["main", ""]);
        assert_eq!(t.cursor(), Some((0, 4)));
    }

    #[test]
    fn dec_line_drawing() {
        let mut t = term(5, 1);
        t.feed(b"\x1b(0lqk\x1b(Bx");
        assert_eq!(text(&t, 0), "┌─┐x");
    }

    #[test]
    fn device_status_reports() {
        let mut t = term(10, 5);
        t.feed(b"\x1b[3;4H\x1b[6n\x1b[c");
        assert_eq!(t.take_response(), b"\x1b[3;4R\x1b[?1;2c");
        assert!(t.take_response().is_empty());
    }

    #[test]
    fn tabs() {
        let mut t = term(20, 1);
        t.feed(b"a\tb");
        assert_eq!(t.view_line(0)[8].ch, 'b');
    }

    #[test]
    fn implicit_cr() {
        let mut t = term(5, 3);
        t.set_implicit_cr(true);
        t.feed(b"ab\ncd");
        assert_eq!(screen(&t), ["ab", "cd", ""]);
    }

    #[test]
    fn title_and_bell() {
        let mut t = term(5, 1);
        t.feed(b"\x1b]0;moj host\x07\x07");
        assert_eq!(t.take_title(), Some("moj host"));
        assert_eq!(t.take_title(), None);
        assert!(t.take_bell());
    }

    #[test]
    fn rep_repeats_last_char() {
        let mut t = term(10, 1);
        t.feed(b"-\x1b[4b");
        assert_eq!(text(&t, 0), "-----");
    }
}
