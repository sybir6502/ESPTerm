//! Rysowanie jednej linii obrazu z bufora znaków.
//!
//! Ta funkcja działa w przerwaniu i ma na linię 31,8 µs (640×480), więc
//! wszystko, co się da, jest liczone raz na wiersz tekstu ([`RowCache`]):
//! kolory, położenie glifu w foncie, atrybuty, kursor. Na każdy znak
//! w linii zostaje wtedy odczyt bajtu glifu, odczyt maski 8 pikseli
//! i dwa słowa wyniku `tło ^ (różnica & maska)`.
//!
//! I2S ESP32 w trybie 8-bitowym wysyła bajty każdego słowa 32-bitowego
//! w kolejności 2, 3, 0, 1, dlatego piksel `x` leży pod indeksem `x ^ 2`.

use crate::font::{GLYPH_COUNT, GLYPH_H, GLYPH_W};
use crate::font_data::GLYPHS;
use crate::screen::{self, CursorShape, Screen, BLINK, STRIKE, UNDERLINE};

/// Maski dla 4 pikseli (bit 3 = lewy piksel) z uwzględnieniem kolejności bajtów I2S.
const NIBBLE_MASK: [u32; 16] = {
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

/// Maski dla 8 pikseli (bajt wiersza glifu, bit 7 = lewy piksel): dwa słowa.
#[cfg_attr(feature = "hw", link_section = ".dram1.espterm_byte_mask")]
static BYTE_MASK: [[u32; 2]; 256] = {
    let mut t = [[0u32; 2]; 256];
    let mut b = 0;
    while b < 256 {
        t[b] = [NIBBLE_MASK[b >> 4], NIBBLE_MASK[b & 0x0F]];
        b += 1;
    }
    t
};

/// Co ile ramek przełącza się faza migania (32 ramki ≈ 0,5 s przy 60 Hz).
pub const BLINK_FRAMES: u32 = 32;

/// Wiersz glifu, na którym rysowane jest podkreślenie i przekreślenie.
const UNDERLINE_ROW: usize = GLYPH_H - 1;
const STRIKE_ROW: usize = 8;

/// Najwięcej kolumn tekstu obsługiwanych przez [`RowCache`].
pub const MAX_COLS: usize = 128;

const DECO_UNDERLINE: u8 = 1;
const DECO_STRIKE: u8 = 2;

/// Wiersz tekstu przygotowany do rysowania jego 16 linii obrazu.
pub struct RowCache {
    row: usize,
    frame: u32,
    sync_idle: u8,
    cols: usize,
    /// Początek glifu w `GLYPHS` (glif × 16).
    off: [u16; MAX_COLS],
    /// Słowo tła (4 piksele) z bitami synchronizacji.
    bg: [u32; MAX_COLS],
    /// `tekst ^ tło`; 0, gdy znak miga i jest w fazie „zgaszony”.
    diff: [u32; MAX_COLS],
    deco: [u8; MAX_COLS],
    any_deco: bool,
    /// Kursor w tym wierszu: kolumna, kształt, `tekst ^ tło` jego komórki
    /// i czy komórka jest zgaszona przez miganie.
    cursor: Option<(usize, CursorShape, u32, bool)>,
}

impl Default for RowCache {
    fn default() -> Self {
        Self::new()
    }
}

impl RowCache {
    pub const fn new() -> Self {
        RowCache {
            row: usize::MAX,
            frame: 0,
            sync_idle: 0,
            cols: 0,
            off: [0; MAX_COLS],
            bg: [0; MAX_COLS],
            diff: [0; MAX_COLS],
            deco: [0; MAX_COLS],
            any_deco: false,
            cursor: None,
        }
    }

    /// Wczytuje wiersz `row` z ekranu (raz na wiersz na ramkę).
    #[inline(always)]
    fn load(&mut self, screen: &Screen, row: usize, frame: u32, sync_idle: u8, cols: usize) {
        let blink_on = (frame / BLINK_FRAMES) % 2 == 0;
        let sync = splat(sync_idle);
        self.any_deco = false;
        self.cursor = None;
        let cursor = screen
            .cursor()
            .filter(|c| c.row == row && c.col < cols && (!c.blink || blink_on));
        for col in 0..cols {
            let v = screen.cell(row, col);
            let g = screen::glyph(v) as usize;
            let g = if g < GLYPH_COUNT { g } else { 0 };
            let fg = splat(screen::fg(v)) | sync;
            let bg = splat(screen::bg(v)) | sync;
            let hidden = v & BLINK != 0 && !blink_on;
            let mut deco = 0;
            if v & UNDERLINE != 0 {
                deco |= DECO_UNDERLINE;
            }
            if v & STRIKE != 0 {
                deco |= DECO_STRIKE;
            }
            self.off[col] = (g * GLYPH_H) as u16;
            self.bg[col] = bg;
            self.diff[col] = if hidden { 0 } else { fg ^ bg };
            self.deco[col] = deco;
            self.any_deco |= deco != 0;
            if let Some(c) = cursor.filter(|c| c.col == col) {
                self.cursor = Some((col, c.shape, fg ^ bg, hidden));
            }
        }
        self.row = row;
        self.frame = frame;
        self.sync_idle = sync_idle;
        self.cols = cols;
    }

    #[inline(always)]
    fn glyph_bits(&self, col: usize, gy: usize) -> u8 {
        // SAFETY: off ≤ (GLYPH_COUNT − 1) × 16 i gy < 16.
        unsafe { *GLYPHS.get_unchecked(self.off[col] as usize + gy) }
    }
}

#[inline(always)]
const fn splat(b: u8) -> u32 {
    b as u32 * 0x0101_0101
}

#[inline(always)]
fn put(out: &mut [u32], col: usize, bg: u32, diff: u32, bits: u8) {
    let m = &BYTE_MASK[bits as usize];
    out[col * 2] = bg ^ (diff & m[0]);
    out[col * 2 + 1] = bg ^ (diff & m[1]);
}

/// Rysuje linię `y` (0..wysokość) do `out` (szerokość/4 słów).
/// `sync_idle` to bity synchronizacji w spoczynku dla danego trybu.
pub fn render_line(screen: &Screen, y: usize, sync_idle: u8, out: &mut [u32]) {
    let mut cache = RowCache::new();
    render_line_cached(screen, y, sync_idle, out, &mut cache);
}

/// Jak [`render_line`], ale dane wiersza tekstu są brane z `cache`
/// (i wczytywane tylko przy zmianie wiersza albo ramki).
#[inline(always)]
pub fn render_line_cached(
    screen: &Screen,
    y: usize,
    sync_idle: u8,
    out: &mut [u32],
    cache: &mut RowCache,
) {
    let row = y / GLYPH_H;
    let gy = y % GLYPH_H;
    let frame = screen.frame();
    let cols = screen.cols().min(out.len() / 2).min(MAX_COLS);
    if cache.row != row
        || cache.frame != frame
        || cache.sync_idle != sync_idle
        || cache.cols != cols
    {
        cache.load(screen, row, frame, sync_idle, cols);
    }
    let c = &*cache;
    let out = &mut out[..cols * 2];

    // Główna pętla: bez rozgałęzień, sprawdzanie granic usuwa `out[..]` wyżej.
    for col in 0..cols {
        let bits = c.glyph_bits(col, gy);
        put(out, col, c.bg[col], c.diff[col], bits);
    }

    // Podkreślenie i przekreślenie: tylko na dwóch liniach wiersza.
    let deco_now = match gy {
        UNDERLINE_ROW => DECO_UNDERLINE,
        STRIKE_ROW => DECO_STRIKE,
        _ => 0,
    };
    if c.any_deco && deco_now != 0 {
        for col in 0..cols {
            if c.deco[col] & deco_now != 0 {
                put(out, col, c.bg[col], c.diff[col], 0xFF);
            }
        }
    }

    if let Some((col, shape, diff, hidden)) = c.cursor {
        let cursor_bits = match shape {
            CursorShape::Block => 0xFF,
            CursorShape::Underline if gy >= GLYPH_H - 2 => 0xFF,
            CursorShape::Bar => 0xC0,
            _ => 0,
        };
        if cursor_bits != 0 {
            let mut bits = if c.deco[col] & deco_now != 0 {
                0xFF
            } else {
                c.glyph_bits(col, gy)
            };
            if hidden {
                bits = 0;
            }
            put(out, col, c.bg[col], diff, bits ^ cursor_bits);
        }
    }
}

const _: () = assert!(GLYPH_W == 8);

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

    /// Pierwotna, prosta wersja rysowania: wzorzec dla wersji z [`RowCache`].
    fn reference_line(screen: &Screen, y: usize, sync_idle: u8, out: &mut [u32]) {
        let row = y / GLYPH_H;
        let gy = y % GLYPH_H;
        let blink_on = (screen.frame() / BLINK_FRAMES) % 2 == 0;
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
        let sync = splat(sync_idle);
        for col in 0..screen.cols().min(out.len() / 2) {
            let v = screen.cell(row, col);
            let mut bits = crate::font::glyph_row(screen::glyph(v), gy);
            if (v & UNDERLINE != 0 && gy == UNDERLINE_ROW) || (v & STRIKE != 0 && gy == STRIKE_ROW)
            {
                bits = 0xFF;
            }
            if v & BLINK != 0 && !blink_on {
                bits = 0;
            }
            if col == cursor_col {
                bits ^= cursor_bits;
            }
            let fg = splat(screen::fg(v)) | sync;
            let bg = splat(screen::bg(v)) | sync;
            let hi = NIBBLE_MASK[(bits >> 4) as usize];
            let lo = NIBBLE_MASK[(bits & 0x0F) as usize];
            out[col * 2] = (fg & hi) | (bg & !hi);
            out[col * 2 + 1] = (fg & lo) | (bg & !lo);
        }
    }

    /// Wersja z pamięcią wiersza rysuje dokładnie to samo co prosta, linia
    /// po linii w kolejności przerwania, dla różnych atrybutów i kursorów.
    #[test]
    fn cached_renderer_matches_reference() {
        let s = Screen::new_leaked(80, 30);
        let mut t = Terminal::new(80, 30, 0);
        t.feed("Zażółć \x1b[4mpodkreślone\x1b[24m \x1b[9mprzekreślone\x1b[29m \x1b[5mmiga\x1b[25m \x1b[4;5;31;42mwszystko\x1b[0m\r\n".as_bytes());
        t.feed(
            "\x1b[7modwrócone\x1b[0m ░▒▓█ ┌─┐ \x1b[38;5;200;48;5;21mkolory\x1b[0m\r\n".as_bytes(),
        );
        let mut cache = RowCache::new();
        let sync = HSYNC | VSYNC;
        for (style, cursor_at) in [
            ("\x1b[2 q", "\x1b[1;9H"),  // stały blok na podkreślonym
            ("\x1b[4 q", "\x1b[1;40H"), // stałe podkreślenie na migającym
            ("\x1b[6 q", "\x1b[2;3H"),  // stała kreska
            ("\x1b[1 q", "\x1b[1;47H"), // migający blok na „wszystko”
        ] {
            t.feed(style.as_bytes());
            t.feed(cursor_at.as_bytes());
            s.update(&mut t);
            for _phase in 0..2 {
                for y in 0..30 * GLYPH_H {
                    let mut a = std::vec![0u32; 160];
                    let mut b = std::vec![0u32; 160];
                    reference_line(&s, y, sync, &mut a);
                    render_line_cached(&s, y, sync, &mut b, &mut cache);
                    assert_eq!(a, b, "linia {y}, kursor {style:?} {cursor_at:?}");
                }
                for _ in 0..BLINK_FRAMES {
                    s.next_frame();
                }
            }
        }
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
