//! Siatka znaków: widoczny ekran i historia przewijania.

use crate::cell::Cell;
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;

/// Siatka znaków z historią przewijania i flagami zmienionych wierszy.
///
/// Flagi `dirty` pozwalają sterownikowi ekranu przerysować tylko zmienione
/// wiersze.
#[derive(Clone, Debug)]
pub struct Grid {
    cols: usize,
    rows: usize,
    lines: Vec<Vec<Cell>>,
    scrollback: VecDeque<Vec<Cell>>,
    max_scrollback: usize,
    dirty: Vec<bool>,
}

impl Grid {
    pub fn new(cols: usize, rows: usize, max_scrollback: usize) -> Self {
        assert!(cols > 0 && rows > 0);
        Grid {
            cols,
            rows,
            lines: vec![vec![Cell::BLANK; cols]; rows],
            scrollback: VecDeque::new(),
            max_scrollback,
            dirty: vec![true; rows],
        }
    }

    #[inline]
    pub fn cols(&self) -> usize {
        self.cols
    }
    #[inline]
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// Wiersz widocznego ekranu (bez uwzględnienia przewinięcia widoku).
    #[inline]
    pub fn line(&self, row: usize) -> &[Cell] {
        &self.lines[row]
    }

    /// Wiersz do modyfikacji; oznacza go jako zmieniony.
    #[inline]
    pub fn line_mut(&mut self, row: usize) -> &mut [Cell] {
        self.dirty[row] = true;
        &mut self.lines[row]
    }

    /// Wypełnia zakres kolumn `[from, to)` w wierszu.
    pub fn fill(&mut self, row: usize, from: usize, to: usize, cell: Cell) {
        let to = to.min(self.cols);
        if from < to {
            self.line_mut(row)[from..to].fill(cell);
        }
    }

    /// Przewija obszar wierszy `[top, bottom]` w górę o `n` linii.
    /// Gdy `save` jest prawdą, wiersze wypadające u góry trafiają do historii.
    pub fn scroll_up(&mut self, top: usize, bottom: usize, n: usize, fill: Cell, save: bool) {
        let n = n.min(bottom + 1 - top);
        if n == 0 {
            return;
        }
        for i in 0..n {
            let row = top + i;
            if save && self.max_scrollback > 0 {
                // Bierzemy najstarszy wiersz z historii zamiast alokować nowy.
                let recycled = if self.scrollback.len() >= self.max_scrollback {
                    self.scrollback.pop_front()
                } else {
                    None
                };
                let mut fresh = recycled.unwrap_or_default();
                fresh.clear();
                fresh.resize(self.cols, fill);
                let old = core::mem::replace(&mut self.lines[row], fresh);
                self.scrollback.push_back(old);
            } else {
                self.lines[row].fill(fill);
            }
        }
        self.lines[top..=bottom].rotate_left(n);
        self.dirty[top..=bottom].fill(true);
    }

    /// Przewija obszar `[top, bottom]` w dół o `n` linii (u góry pojawiają się puste).
    pub fn scroll_down(&mut self, top: usize, bottom: usize, n: usize, fill: Cell) {
        let n = n.min(bottom + 1 - top);
        if n == 0 {
            return;
        }
        self.lines[top..=bottom].rotate_right(n);
        for row in top..top + n {
            self.lines[row].fill(fill);
        }
        self.dirty[top..=bottom].fill(true);
    }

    pub fn clear(&mut self, fill: Cell) {
        for row in 0..self.rows {
            self.line_mut(row).fill(fill);
        }
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    pub fn clear_scrollback(&mut self) {
        self.scrollback.clear();
    }

    /// Wiersz widoczny po przewinięciu widoku o `offset` linii wstecz.
    ///
    /// Wiersze z historii mogą być krótsze lub dłuższe niż `cols()`, jeśli
    /// po ich zapisaniu zmienił się rozmiar ekranu. Sterownik ekranu ma
    /// dopełniać brakujące kolumny spacjami.
    pub fn view_line(&self, row: usize, offset: usize) -> &[Cell] {
        let offset = offset.min(self.scrollback.len());
        if row < offset {
            &self.scrollback[self.scrollback.len() - offset + row]
        } else {
            &self.lines[row - offset]
        }
    }

    /// Zwraca, czy wiersz zmienił się od ostatniego wywołania, i zeruje flagę.
    pub fn take_dirty(&mut self, row: usize) -> bool {
        core::mem::replace(&mut self.dirty[row], false)
    }

    pub fn mark_all_dirty(&mut self) {
        self.dirty.fill(true);
    }

    /// Zmienia rozmiar bez zawijania tekstu na nowo: wiersze są przycinane
    /// lub dopełniane, a nadmiarowe wiersze od góry idą do historii.
    pub fn resize(&mut self, cols: usize, rows: usize) {
        assert!(cols > 0 && rows > 0);
        for line in &mut self.lines {
            line.resize(cols, Cell::BLANK);
        }
        while self.lines.len() > rows {
            let l = self.lines.remove(0);
            if self.max_scrollback > 0 {
                if self.scrollback.len() >= self.max_scrollback {
                    self.scrollback.pop_front();
                }
                self.scrollback.push_back(l);
            }
        }
        while self.lines.len() < rows {
            self.lines.push(vec![Cell::BLANK; cols]);
        }
        self.cols = cols;
        self.rows = rows;
        self.dirty = vec![true; rows];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(g: &mut Grid, row: usize, ch: char) {
        g.line_mut(row)[0].ch = ch;
    }

    #[test]
    fn scroll_saves_history_and_recycles() {
        let mut g = Grid::new(4, 3, 2);
        for (r, c) in ['a', 'b', 'c'].into_iter().enumerate() {
            put(&mut g, r, c);
        }
        g.scroll_up(0, 2, 1, Cell::BLANK, true);
        assert_eq!(g.line(0)[0].ch, 'b');
        assert_eq!(g.line(2)[0].ch, ' ');
        assert_eq!(g.view_line(0, 1)[0].ch, 'a');
        g.scroll_up(0, 2, 2, Cell::BLANK, true);
        g.scroll_up(0, 2, 1, Cell::BLANK, true);
        assert_eq!(g.scrollback_len(), 2);
    }

    #[test]
    fn region_scroll_down() {
        let mut g = Grid::new(4, 4, 0);
        for (r, c) in ['a', 'b', 'c', 'd'].into_iter().enumerate() {
            put(&mut g, r, c);
        }
        g.scroll_down(1, 2, 1, Cell::BLANK);
        let col: std::string::String = (0..4).map(|r| g.line(r)[0].ch).collect();
        assert_eq!(col, "a bd");
    }
}
