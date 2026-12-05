//! Kolory: paleta xterm-256 sprowadzona do 64 kolorów sprzętowych (RGB222).
//!
//! Bajt piksela wysyłany na piny: bity 0–1 czerwony, 2–3 zielony,
//! 4–5 niebieski, 6 HSYNC, 7 VSYNC (jak w FabGL dla tej płytki).

pub const HSYNC: u8 = 1 << 6;
pub const VSYNC: u8 = 1 << 7;
pub const SYNC_MASK: u8 = HSYNC | VSYNC;

/// Domyślny kolor tekstu i tła (indeksy palety).
pub const DEFAULT_FG: u8 = 7;
pub const DEFAULT_BG: u8 = 0;

/// Składowa 0–255 na poziom 2-bitowy 0–3 (progi 0, 85, 170, 255).
const fn level(v: u8) -> u8 {
    ((v as u16 + 42) / 85) as u8
}

/// Kolor RGB888 na bajt RGB222 (bez bitów synchronizacji).
pub const fn rgb222(r: u8, g: u8, b: u8) -> u8 {
    level(r) | (level(g) << 2) | (level(b) << 4)
}

/// Bajt RGB222 z powrotem na RGB888 (do podglądu na PC).
pub const fn rgb888(c: u8) -> (u8, u8, u8) {
    ((c & 3) * 85, ((c >> 2) & 3) * 85, ((c >> 4) & 3) * 85)
}

/// Kolor palety xterm-256 jako RGB888. Kolory 0–15 to klasyczna paleta
/// VGA, którą sprzęt odwzorowuje dokładnie.
pub const fn xterm_rgb(i: u8) -> (u8, u8, u8) {
    const ANSI: [(u8, u8, u8); 16] = [
        (0, 0, 0),
        (170, 0, 0),
        (0, 170, 0),
        (170, 85, 0),
        (0, 0, 170),
        (170, 0, 170),
        (0, 170, 170),
        (170, 170, 170),
        (85, 85, 85),
        (255, 85, 85),
        (85, 255, 85),
        (255, 255, 85),
        (85, 85, 255),
        (255, 85, 255),
        (85, 255, 255),
        (255, 255, 255),
    ];
    const CUBE: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        0..=15 => ANSI[i as usize],
        16..=231 => {
            let n = i - 16;
            (
                CUBE[(n / 36) as usize],
                CUBE[((n / 6) % 6) as usize],
                CUBE[(n % 6) as usize],
            )
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            (v, v, v)
        }
    }
}

/// Indeks palety → bajt RGB222.
pub static PALETTE: [u8; 256] = {
    let mut p = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        let (r, g, b) = xterm_rgb(i as u8);
        p[i] = rgb222(r, g, b);
        i += 1;
    }
    p
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_colors_are_exact() {
        for i in 0..16u8 {
            assert_eq!(rgb888(PALETTE[i as usize]), xterm_rgb(i), "kolor {i}");
        }
        assert_eq!(PALETTE[0], 0);
        assert_eq!(PALETTE[15], 0x3F);
        assert_eq!(PALETTE[196], rgb222(255, 0, 0));
    }

    #[test]
    fn sync_bits_not_used_by_colors() {
        assert!(PALETTE.iter().all(|c| c & SYNC_MASK == 0));
    }
}
