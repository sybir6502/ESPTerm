//! Font ESPTerm 8x16 (wycinek Terminus Font, SIL OFL 1.1).

use crate::font_data::{ASCII_COUNT, ASCII_FIRST, EXTRA_CODEPOINTS, GLYPHS};

pub use crate::font_data::GLYPH_COUNT;

pub const GLYPH_W: usize = 8;
pub const GLYPH_H: usize = 16;

/// Glif spacji (pierwszy w tablicy).
pub const SPACE: u16 = 0;

/// Indeks glifu dla znaku. Znaki spoza fontu dostają `U+FFFD` (�),
/// a znaki sterujące spację.
pub fn glyph_index(c: char) -> u16 {
    let cp = c as u32;
    if (ASCII_FIRST..ASCII_FIRST + ASCII_COUNT as u32).contains(&cp) {
        return (cp - ASCII_FIRST) as u16;
    }
    if cp < 0x20 || (0x7F..0xA0).contains(&cp) {
        return SPACE;
    }
    match EXTRA_CODEPOINTS.binary_search(&cp) {
        Ok(i) => (ASCII_COUNT + i) as u16,
        Err(_) => replacement(),
    }
}

fn replacement() -> u16 {
    match EXTRA_CODEPOINTS.binary_search(&0xFFFD) {
        Ok(i) => (ASCII_COUNT + i) as u16,
        Err(_) => (b'?' as u32 - ASCII_FIRST) as u16,
    }
}

/// Wiersz `row` (0–15) glifu; bit 7 to lewy piksel.
#[inline(always)]
pub fn glyph_row(glyph: u16, row: usize) -> u8 {
    GLYPHS[glyph as usize * GLYPH_H + row]
}

/// Czy font ma znak (bez zastępowania przez �).
pub fn has_glyph(c: char) -> bool {
    let cp = c as u32;
    (ASCII_FIRST..ASCII_FIRST + ASCII_COUNT as u32).contains(&cp)
        || EXTRA_CODEPOINTS.binary_search(&cp).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use term_core::Codepage;

    #[test]
    fn coverage() {
        for c in "zażółć gęślą jaźń ZAŻÓŁĆ GĘŚLĄ JAŹŃ €„”–—…•°±".chars()
        {
            assert!(has_glyph(c), "brak glifu {c:?}");
        }
        for c in "┌─┬┐│├┼┤└┴┘╔═╦╗║╠╬╣╚╩╝░▒▓█▀▄▌▐■←↑→↓♠♥♦♣Привет αβγ".chars()
        {
            assert!(c == ' ' || has_glyph(c), "brak glifu {c:?}");
        }
        // Każdy znak stron kodowych z term-core musi mieć glif.
        for cp in Codepage::ALL {
            for b in 0x20..=0xFFu8 {
                if let Some(c) = cp.decode(b) {
                    if !c.is_control() {
                        assert!(has_glyph(c), "{}: bajt {b:#04x} = {c:?}", cp.name());
                    }
                }
            }
        }
    }

    #[test]
    fn lookup() {
        assert_eq!(glyph_index(' '), SPACE);
        assert_eq!(glyph_index('A'), 0x21);
        assert_eq!(glyph_index('\u{7}'), SPACE);
        assert_eq!(glyph_index('😀'), glyph_index('\u{FFFD}'));
        assert_ne!(glyph_index('ą'), glyph_index('\u{FFFD}'));
        // „A”: pusta góra, poprzeczka w środku.
        let a = glyph_index('A');
        assert_eq!(glyph_row(a, 0), 0);
        assert_eq!(glyph_row(a, 7), 0x7E);
    }

    #[test]
    fn extra_codepoints_sorted() {
        assert!(EXTRA_CODEPOINTS.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(ASCII_COUNT + EXTRA_CODEPOINTS.len(), GLYPH_COUNT);
    }
}
