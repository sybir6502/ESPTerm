//! Wyjście obrazu.
//!
//! Docelowo: sterownik VGA (etap 1 planu, zob. README). Do tego czasu
//! `LogDisplay` wypisuje zmienione wiersze na konsolę USB, co wystarcza
//! do sprawdzenia łącza i emulatora.

use std::time::{Duration, Instant};
use term_core::Terminal;

pub trait Display {
    /// Rysuje zmienione wiersze terminala.
    fn render(&mut self, term: &mut Terminal);
}

/// Tymczasowy „ekran” na konsoli USB.
pub struct LogDisplay {
    last: Instant,
}

impl LogDisplay {
    pub fn new() -> Self {
        LogDisplay {
            last: Instant::now(),
        }
    }
}

impl Display for LogDisplay {
    fn render(&mut self, term: &mut Terminal) {
        // Nie częściej niż 5 razy na sekundę, żeby nie zalać konsoli.
        if self.last.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last = Instant::now();
        for row in 0..term.rows() {
            if term.take_dirty(row) {
                let text: String = term.view_line(row).iter().map(|c| c.ch).collect();
                println!("|{row:2}| {}", text.trim_end());
            }
        }
        if let Some(title) = term.take_title() {
            println!("[tytuł] {title}");
        }
    }
}
