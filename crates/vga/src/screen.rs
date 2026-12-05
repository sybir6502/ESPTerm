//! Bufor znaków czytany przez przerwanie VGA.
//!
//! Każda komórka to jedno `AtomicU32`, więc zadanie główne i przerwanie
//! nie potrzebują blokad: przerwanie zawsze widzi całą komórkę, najwyżej
//! starą albo nową.

use crate::color::{DEFAULT_BG, DEFAULT_FG, PALETTE};
use crate::font::{glyph_index, SPACE};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use term_core::{Attrs, Cell, CursorStyle, Terminal};

// Układ komórki: bity 0–15 glif, 16–21 kolor tekstu (RGB222), 22 podkreślenie,
// 23 przekreślenie, 24–29 kolor tła (RGB222), 30 miganie.
const FG_SHIFT: u32 = 16;
const BG_SHIFT: u32 = 24;
pub(crate) const UNDERLINE: u32 = 1 << 22;
pub(crate) const STRIKE: u32 = 1 << 23;
pub(crate) const BLINK: u32 = 1 << 30;

#[inline(always)]
pub(crate) const fn pack(glyph: u16, fg: u8, bg: u8, flags: u32) -> u32 {
    glyph as u32 | ((fg as u32 & 0x3F) << FG_SHIFT) | ((bg as u32 & 0x3F) << BG_SHIFT) | flags
}
#[inline(always)]
pub(crate) const fn glyph(v: u32) -> u16 {
    v as u16
}
#[inline(always)]
pub(crate) const fn fg(v: u32) -> u8 {
    ((v >> FG_SHIFT) & 0x3F) as u8
}
#[inline(always)]
pub(crate) const fn bg(v: u32) -> u8 {
    ((v >> BG_SHIFT) & 0x3F) as u8
}

/// Kształt kursora na ekranie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Underline,
    Bar,
}

// Kursor: bity 0–7 kolumna, 8–15 wiersz, 16 widoczny, 17–18 kształt, 19 miga.
const CUR_VISIBLE: u32 = 1 << 16;
const CUR_BLINK: u32 = 1 << 19;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cursor {
    pub row: usize,
    pub col: usize,
    pub shape: CursorShape,
    pub blink: bool,
}

/// Bufor znaków ekranu i stan kursora.
pub struct Screen {
    cells: &'static [AtomicU32],
    cols: usize,
    rows: usize,
    cursor: AtomicU32,
    /// Licznik ramek zwiększany przez przerwanie (miganie kursora i tekstu).
    frame: AtomicU32,
}

impl Screen {
    /// Tworzy ekran na podanym buforze (`cols * rows` komórek). Na ESP32
    /// bufor powinien leżeć w wewnętrznym RAM (zob. `hw`).
    pub fn new(cells: &'static [AtomicU32], cols: usize, rows: usize) -> Self {
        assert!(cells.len() >= cols * rows && cols <= 256 && rows <= 256);
        let blank = pack(
            SPACE,
            PALETTE[DEFAULT_FG as usize],
            PALETTE[DEFAULT_BG as usize],
            0,
        );
        for c in cells {
            c.store(blank, Relaxed);
        }
        Screen {
            cells,
            cols,
            rows,
            cursor: AtomicU32::new(0),
            frame: AtomicU32::new(0),
        }
    }

    /// Ekran z buforem na stercie (testy i podgląd na PC).
    pub fn new_leaked(cols: usize, rows: usize) -> Self {
        let cells = alloc::vec::Vec::from_iter((0..cols * rows).map(|_| AtomicU32::new(0)));
        Self::new(
            alloc::boxed::Box::leak(cells.into_boxed_slice()),
            cols,
            rows,
        )
    }

    #[inline(always)]
    pub fn cols(&self) -> usize {
        self.cols
    }
    #[inline(always)]
    pub fn rows(&self) -> usize {
        self.rows
    }

    #[inline(always)]
    pub(crate) fn cell(&self, row: usize, col: usize) -> u32 {
        self.cells[row * self.cols + col].load(Relaxed)
    }

    #[inline(always)]
    pub fn frame(&self) -> u32 {
        self.frame.load(Relaxed)
    }
    /// Zwiększa licznik ramek (wywołuje przerwanie na końcu ramki).
    #[inline(always)]
    pub fn next_frame(&self) {
        self.frame.fetch_add(1, Relaxed);
    }

    #[inline(always)]
    pub(crate) fn cursor(&self) -> Option<Cursor> {
        let v = self.cursor.load(Relaxed);
        (v & CUR_VISIBLE != 0).then_some(Cursor {
            col: (v & 0xFF) as usize,
            row: ((v >> 8) & 0xFF) as usize,
            shape: match (v >> 17) & 3 {
                1 => CursorShape::Underline,
                2 => CursorShape::Bar,
                _ => CursorShape::Block,
            },
            blink: v & CUR_BLINK != 0,
        })
    }

    /// Ustawia kursor (`None` ukrywa go).
    pub fn set_cursor(&self, pos: Option<(usize, usize)>, shape: CursorShape, blink: bool) {
        let v = match pos {
            Some((row, col)) if row < self.rows && col < self.cols => {
                let s = match shape {
                    CursorShape::Block => 0,
                    CursorShape::Underline => 1,
                    CursorShape::Bar => 2,
                };
                col as u32
                    | (row as u32) << 8
                    | CUR_VISIBLE
                    | s << 17
                    | if blink { CUR_BLINK } else { 0 }
            }
            _ => 0,
        };
        self.cursor.store(v, Relaxed);
    }

    /// Wpisuje znak z atrybutami w komórkę (np. dla menu i paska stanu).
    pub fn put(&self, row: usize, col: usize, cell: &Cell, reverse_all: bool) {
        if row < self.rows && col < self.cols {
            self.cells[row * self.cols + col].store(convert(cell, reverse_all), Relaxed);
        }
    }

    /// Przepisuje zmienione wiersze terminala na ekran i ustawia kursor.
    pub fn update(&self, term: &mut Terminal) {
        let reverse_all = term.modes().reverse_video;
        for row in 0..self.rows.min(term.rows()) {
            if !term.take_dirty(row) {
                continue;
            }
            let line = term.view_line(row);
            for col in 0..self.cols {
                let cell = line.get(col).copied().unwrap_or(Cell::BLANK);
                self.put(row, col, &cell, reverse_all);
            }
        }
        let (shape, blink) = match term.cursor_style() {
            CursorStyle::BlinkingBlock => (CursorShape::Block, true),
            CursorStyle::SteadyBlock => (CursorShape::Block, false),
            CursorStyle::BlinkingUnderline => (CursorShape::Underline, true),
            CursorStyle::SteadyUnderline => (CursorShape::Underline, false),
            CursorStyle::BlinkingBar => (CursorShape::Bar, true),
            CursorStyle::SteadyBar => (CursorShape::Bar, false),
        };
        self.set_cursor(term.cursor(), shape, blink);
    }
}

/// Komórka terminala → komórka ekranu (kolory sprzętowe, glif, flagi).
fn convert(cell: &Cell, reverse_all: bool) -> u32 {
    let a = cell.attrs;
    let mut fg = if a.has(Attrs::DEFAULT_FG) {
        DEFAULT_FG
    } else {
        cell.fg
    };
    let mut bg = if a.has(Attrs::DEFAULT_BG) {
        DEFAULT_BG
    } else {
        cell.bg
    };
    // Pogrubienie jako jaśniejszy kolor, przyciemnienie jako ciemniejszy
    // (font ma jedną grubość).
    if a.has(Attrs::BOLD) && fg < 8 {
        fg += 8;
    } else if a.has(Attrs::DIM) && (8..16).contains(&fg) {
        fg -= 8;
    }
    if a.has(Attrs::REVERSE) != reverse_all {
        core::mem::swap(&mut fg, &mut bg);
    }
    let glyph = if a.has(Attrs::HIDDEN) {
        SPACE
    } else {
        glyph_index(cell.ch)
    };
    let mut flags = 0;
    if a.has(Attrs::UNDERLINE) {
        flags |= UNDERLINE;
    }
    if a.has(Attrs::STRIKE) {
        flags |= STRIKE;
    }
    if a.has(Attrs::BLINK) {
        flags |= BLINK;
    }
    pack(glyph, PALETTE[fg as usize], PALETTE[bg as usize], flags)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::rgb222;

    #[test]
    fn conversion_of_attributes() {
        let s = Screen::new_leaked(10, 2);
        let mut t = Terminal::new(10, 2, 0);
        t.feed(b"\x1b[1mA\x1b[0;7mB\x1b[0;31;44;4mC\x1b[0;8mD");
        s.update(&mut t);
        let a = s.cell(0, 0);
        assert_eq!(fg(a), PALETTE[15]); // pogrubiony domyślny = biały
        let b = s.cell(0, 1);
        assert_eq!((fg(b), bg(b)), (PALETTE[0], PALETTE[7]));
        let c = s.cell(0, 2);
        assert_eq!((fg(c), bg(c)), (rgb222(170, 0, 0), rgb222(0, 0, 170)));
        assert!(c & UNDERLINE != 0);
        assert_eq!(glyph(s.cell(0, 3)), SPACE); // ukryty
        assert_eq!(s.cursor().map(|c| (c.row, c.col)), Some((0, 4)));
    }

    #[test]
    fn only_dirty_rows_are_copied() {
        let s = Screen::new_leaked(4, 2);
        let mut t = Terminal::new(4, 2, 0);
        t.feed(b"ab");
        s.update(&mut t);
        // Zmiana bezpośrednio na ekranie przetrwa, bo wiersz 0 nie jest „brudny”.
        s.put(
            0,
            3,
            &Cell {
                ch: 'X',
                ..Cell::BLANK
            },
            false,
        );
        t.feed(b"\r\ncd");
        s.update(&mut t);
        assert_eq!(glyph(s.cell(0, 3)), glyph_index('X'));
        assert_eq!(glyph(s.cell(1, 0)), glyph_index('c'));
    }

    #[test]
    fn hidden_cursor() {
        let s = Screen::new_leaked(4, 2);
        let mut t = Terminal::new(4, 2, 0);
        t.feed(b"\x1b[?25l\x1b[4 q");
        s.update(&mut t);
        assert_eq!(s.cursor(), None);
        t.feed(b"\x1b[?25h");
        s.update(&mut t);
        assert_eq!(s.cursor().unwrap().shape, CursorShape::Underline);
    }
}
