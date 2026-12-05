//! Komórka ekranu i jej atrybuty.
//!
//! Komórka zajmuje 8 bajtów, więc ekran 80×30 to około 19 KB.
//! To ważne, bo bufor czytany przez sterownik VGA musi być w wewnętrznym RAM ESP32.

/// Kolor w palecie 256 kolorów xterm (0–15 to kolory ANSI, 16–231 to sześcian
/// 6×6×6, 232–255 to szarości). True color (`38;2;r;g;b`) jest zamieniany na
/// najbliższy kolor z palety już przy parsowaniu. Sterownik VGA i tak mapuje
/// paletę na 64 kolory sprzętowe.
pub type Color = u8;

/// Atrybuty komórki zapisane jako maska bitowa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Attrs(pub u16);

impl Attrs {
    pub const BOLD: u16 = 1 << 0;
    pub const DIM: u16 = 1 << 1;
    pub const ITALIC: u16 = 1 << 2;
    pub const UNDERLINE: u16 = 1 << 3;
    pub const BLINK: u16 = 1 << 4;
    pub const REVERSE: u16 = 1 << 5;
    pub const HIDDEN: u16 = 1 << 6;
    pub const STRIKE: u16 = 1 << 7;
    /// Pole `fg` jest nieistotne: użyj domyślnego koloru tekstu.
    pub const DEFAULT_FG: u16 = 1 << 8;
    /// Pole `bg` jest nieistotne: użyj domyślnego koloru tła.
    pub const DEFAULT_BG: u16 = 1 << 9;

    pub const fn empty() -> Self {
        Attrs(Self::DEFAULT_FG | Self::DEFAULT_BG)
    }
    #[inline]
    pub const fn has(self, flag: u16) -> bool {
        self.0 & flag != 0
    }
    #[inline]
    pub fn set(&mut self, flag: u16, on: bool) {
        if on {
            self.0 |= flag
        } else {
            self.0 &= !flag
        }
    }
}

/// Jedna komórka siatki ekranu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    pub ch: char,
    pub fg: Color,
    pub bg: Color,
    pub attrs: Attrs,
}

impl Cell {
    pub const BLANK: Cell = Cell {
        ch: ' ',
        fg: 7,
        bg: 0,
        attrs: Attrs::empty(),
    };

    /// Pusta komórka z kolorem tła pióra (xterm „background color erase”).
    #[inline]
    pub fn blank_with(pen: &Cell) -> Cell {
        let mut attrs = Attrs::empty();
        attrs.set(Attrs::DEFAULT_BG, pen.attrs.has(Attrs::DEFAULT_BG));
        Cell {
            ch: ' ',
            fg: 7,
            bg: pen.bg,
            attrs,
        }
    }
}

impl Default for Cell {
    fn default() -> Self {
        Cell::BLANK
    }
}

/// Zamienia kolor RGB na najbliższy indeks palety xterm-256.
pub fn rgb_to_256(r: u8, g: u8, b: u8) -> Color {
    // Kandydat z sześcianu 6x6x6.
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    fn nearest(v: u8) -> usize {
        let mut best = 0;
        for (i, l) in LEVELS.iter().enumerate() {
            if (*l as i16 - v as i16).abs() < (LEVELS[best] as i16 - v as i16).abs() {
                best = i;
            }
        }
        best
    }
    let (ri, gi, bi) = (nearest(r), nearest(g), nearest(b));
    let cube = (16 + 36 * ri + 6 * gi + bi) as u8;
    let dist = |a: (u8, u8, u8)| -> u32 {
        let d = |x: u8, y: u8| (x as i32 - y as i32).pow(2) as u32;
        d(a.0, r) + d(a.1, g) + d(a.2, b)
    };
    let cube_rgb = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    // Kandydat z szarości 232..=255 (8, 18, ..., 238).
    let avg = (r as u32 + g as u32 + b as u32) / 3;
    let gi = if avg < 8 { 0 } else { ((avg - 8) / 10).min(23) };
    let gv = (8 + gi * 10) as u8;
    if dist((gv, gv, gv)) < dist(cube_rgb) {
        232 + gi as u8
    } else {
        cube
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_is_compact() {
        assert_eq!(core::mem::size_of::<Cell>(), 8);
    }

    #[test]
    fn rgb_mapping() {
        assert_eq!(rgb_to_256(0, 0, 0), 16);
        assert_eq!(rgb_to_256(255, 0, 0), 196);
        assert_eq!(rgb_to_256(255, 255, 255), 231);
        assert_eq!(rgb_to_256(128, 128, 128), 244);
    }
}
