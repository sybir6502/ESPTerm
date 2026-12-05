//! Rysowanie jednej linii obrazu z bufora znaków.
//!
//! Ta funkcja działa w przerwaniu, więc jest prosta i szybka: na każde
//! 4 piksele dwa odczyty tablicy i trzy operacje bitowe.
//!
//! I2S ESP32 w trybie 8-bitowym wysyła bajty każdego słowa 32-bitowego
//! w kolejności 2, 3, 0, 1, dlatego piksel `x` leży pod indeksem `x ^ 2`.

use crate::font::{glyph_row, GLYPH_H, GLYPH_W};
use crate::screen::{self, CursorShape, Screen, BLINK, STRIKE, UNDERLINE};

/// Maski dla 4 pikseli (bit 3 = lewy piksel) z uwzględnieniem kolejności bajtów I2S.
#[cfg_attr(feature = "hw", link_section = ".dram1.espterm_nibble_mask")]
static NIBBLE_MASK: [u32; 16] = {
    let mut t = [0u32; 16];
    let mut n = 0;
    while n < 16 {
        let mut k = 0;
        while k < 4 {
            if n & (8 >> k) != 0 {
                t[n] |= 0xFF << (8 * (k ^ 2));
            }
            k += 1;
        }
        n += 1;
    }
    t
};

/// Co ile ramek przełącza się faza migania (32 ramki ≈ 0,5 s przy 60 Hz).
pub const BLINK_FRAMES: u32 = 32;

/// Wiersz glifu, na którym rysowane jest podkreślenie i przekreślenie.
const UNDERLINE_ROW: usize = GLYPH_H - 1;
const STRIKE_ROW: usize = 8;

/// Rysuje linię `y` (0..wysokość) do `out` (szerokość/4 słów).
/// `sync_idle` to bity synchronizacji w spoczynku dla danego trybu.
#[inline(always)]
pub fn render_line(screen: &Screen, y: usize, sync_idle: u8, out: &mut [u32]) {
    let row = y / GLYPH_H;
    let gy = y % GLYPH_H;
    let frame = screen.frame();
    let blink_on = (frame / BLINK_FRAMES) % 2 == 0;
    let cursor = screen
        .cursor()
        .filter(|c| c.row == row && (!c.blink || blink_on));
    let cursor_col = cursor.map_or(usize::MAX, |c| c.col);
    let cursor_bits = match cursor.map(|c| c.shape) {
        Some(CursorShape::Block) => 0xFF,
        Some(CursorShape::Underline) if gy >= GLYPH_H - 2 => 0xFF,
        Some(CursorShape::Bar) => 0xC0,
        _ => 0,
    };
    let sync = u32::from_ne_bytes([sync_idle; 4]);
    let cols = screen.cols().min(out.len() / 2);
    for col in 0..cols {
        let v = screen.cell(row, col);
        let mut bits = glyph_row(screen::glyph(v), gy);
        if (v & UNDERLINE != 0 && gy == UNDERLINE_ROW) || (v & STRIKE != 0 && gy == STRIKE_ROW) {
            bits = 0xFF;
        }
        if v & BLINK != 0 && !blink_on {
            bits = 0;
        }
        if col == cursor_col {
            bits ^= cursor_bits;
        }
        let fg = u32::from_ne_bytes([screen::fg(v); 4]) | sync;
        let bg = u32::from_ne_bytes([screen::bg(v); 4]) | sync;
        let hi = NIBBLE_MASK[(bits >> 4) as usize];
        let lo = NIBBLE_MASK[(bits & 0x0F) as usize];
        out[col * 2] = (fg & hi) | (bg & !hi);
        out[col * 2 + 1] = (fg & lo) | (bg & !lo);
    }
}

/// Bajt piksela `x` z linii wyrenderowanej przez [`render_line`].
pub fn pixel_at(line: &[u32], x: usize) -> u8 {
    let word = line[x / 4].to_ne_bytes();
    word[(x % 4) ^ 2]
}

/// Podgląd całego ekranu jako obraz RGB888 (testy i narzędzia na PC).
pub fn preview_rgb(screen: &Screen) -> alloc::vec::Vec<u8> {
    let (w, h) = (screen.cols() * GLYPH_W, screen.rows() * GLYPH_H);
    let mut img = alloc::vec::Vec::with_capacity(w * h * 3);
    let mut line = alloc::vec![0u32; w / 4];
    for y in 0..h {
        render_line(screen, y, 0, &mut line);
        for x in 0..w {
            let (r, g, b) = crate::color::rgb888(pixel_at(&line, x));
            img.extend_from_slice(&[r, g, b]);
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::{HSYNC, PALETTE, SYNC_MASK, VSYNC};
    use term_core::Terminal;

    fn line_of(screen: &Screen, y: usize, sync: u8) -> std::vec::Vec<u32> {
        let mut l = std::vec![0u32; screen.cols() * 2];
        render_line(screen, y, sync, &mut l);
        l
    }

    #[test]
    fn nibble_masks_follow_i2s_byte_order() {
        // Lewy piksel czwórki (bit 3) to bajt 2 słowa.
        assert_eq!(NIBBLE_MASK[0b1000], 0x00FF_0000);
        assert_eq!(NIBBLE_MASK[0b0100], 0xFF00_0000);
        assert_eq!(NIBBLE_MASK[0b0010], 0x0000_00FF);
        assert_eq!(NIBBLE_MASK[0b0001], 0x0000_FF00);
        assert_eq!(NIBBLE_MASK[0b1111], 0xFFFF_FFFF);
    }

    #[test]
    fn glyph_pixels_and_colors() {
        let s = Screen::new_leaked(4, 1);
        let mut t = Terminal::new(4, 1, 0);
        t.feed(b"\x1b[?25l\x1b[31;42mA");
        s.update(&mut t);
        let (fg, bg) = (PALETTE[1], PALETTE[2]);
        // Wiersz 7 litery „A” w Terminusie to 0x7E: .######.
        let l = line_of(&s, 7, 0);
        let px: std::vec::Vec<u8> = (0..8).map(|x| pixel_at(&l, x)).collect();
        assert_eq!(px, [bg, fg, fg, fg, fg, fg, fg, bg]);
        // Druga komórka (spacja, kolory domyślne) jest czarna.
        assert!((8..16).all(|x| pixel_at(&l, x) == 0));
    }

    #[test]
    fn sync_bits_are_kept() {
        let s = Screen::new_leaked(2, 1);
        let l = line_of(&s, 0, HSYNC | VSYNC);
        assert!((0..16).all(|x| pixel_at(&l, x) & SYNC_MASK == SYNC_MASK));
    }

    #[test]
    fn cursor_and_underline() {
        let s = Screen::new_leaked(2, 1);
        let mut t = Terminal::new(2, 1, 0);
        t.feed(b"\x1b[4m_\x1b[0m\x1b[2 q"); // kursor: stały blok w kolumnie 1
        s.update(&mut t);
        let l = line_of(&s, 3, 0);
        assert!(
            (8..16).all(|x| pixel_at(&l, x) == PALETTE[7]),
            "kursor blokowy"
        );
        let l = line_of(&s, 15, 0);
        assert!(
            (0..8).all(|x| pixel_at(&l, x) == PALETTE[7]),
            "podkreślenie"
        );
    }

    #[test]
    fn blinking_cursor_follows_frame_counter() {
        let s = Screen::new_leaked(1, 1);
        let mut t = Terminal::new(1, 1, 0);
        t.feed(b"\x1b[1 q");
        s.update(&mut t);
        let on = line_of(&s, 0, 0);
        for _ in 0..BLINK_FRAMES {
            s.next_frame();
        }
        let off = line_of(&s, 0, 0);
        assert_ne!(on, off);
    }
}
