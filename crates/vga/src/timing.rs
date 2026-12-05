//! Tryby obrazu VGA.

use crate::font::{GLYPH_H, GLYPH_W};

/// Parametry trybu VGA. Linia pozioma: obszar widoczny, front porch,
/// impuls synchronizacji, back porch (w pikselach). Pionowo tak samo w liniach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub name: &'static str,
    pub pixel_clock_hz: u32,
    pub h_visible: u16,
    pub h_front: u16,
    pub h_sync: u16,
    pub h_back: u16,
    /// Impuls synchronizacji poziomej to stan niski.
    pub h_sync_negative: bool,
    pub v_visible: u16,
    pub v_front: u16,
    pub v_sync: u16,
    pub v_back: u16,
    pub v_sync_negative: bool,
}

/// 640×480 przy 60 Hz: 80×30 znaków.
pub const VGA_640X480_60: Timing = Timing {
    name: "640x480@60",
    pixel_clock_hz: 25_175_000,
    h_visible: 640,
    h_front: 16,
    h_sync: 96,
    h_back: 48,
    h_sync_negative: true,
    v_visible: 480,
    v_front: 10,
    v_sync: 2,
    v_back: 33,
    v_sync_negative: true,
};

/// 640×400 przy 70 Hz (klasyczny tryb tekstowy PC): 80×25 znaków.
pub const VGA_640X400_70: Timing = Timing {
    name: "640x400@70",
    pixel_clock_hz: 25_175_000,
    h_visible: 640,
    h_front: 16,
    h_sync: 96,
    h_back: 48,
    h_sync_negative: true,
    v_visible: 400,
    v_front: 12,
    v_sync: 2,
    v_back: 35,
    v_sync_negative: false,
};

impl Timing {
    pub const fn h_blank(&self) -> usize {
        (self.h_front + self.h_sync + self.h_back) as usize
    }
    pub const fn h_total(&self) -> usize {
        self.h_visible as usize + self.h_blank()
    }
    pub const fn v_total(&self) -> usize {
        (self.v_visible + self.v_front + self.v_sync + self.v_back) as usize
    }
    pub const fn cols(&self) -> usize {
        self.h_visible as usize / GLYPH_W
    }
    pub const fn rows(&self) -> usize {
        self.v_visible as usize / GLYPH_H
    }
    /// Częstotliwość odświeżania w mHz (dla logów i testów).
    pub const fn refresh_mhz(&self) -> u32 {
        (self.pixel_clock_hz as u64 * 1000 / (self.h_total() * self.v_total()) as u64) as u32
    }

    /// Bity synchronizacji w spoczynku (poza impulsem), w formacie bajtu piksela.
    pub const fn sync_idle(&self) -> u8 {
        (if self.h_sync_negative {
            crate::color::HSYNC
        } else {
            0
        }) | (if self.v_sync_negative {
            crate::color::VSYNC
        } else {
            0
        })
    }

    /// Sprawdza ograniczenia sterownika: pełne znaki i bufory DMA ≤ 4092 bajty.
    pub const fn is_supported(&self) -> bool {
        self.h_visible as usize % (GLYPH_W * 4) == 0
            && self.v_visible as usize % GLYPH_H == 0
            && self.h_blank() % 4 == 0
            && self.h_total() <= 4092
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_modes() {
        assert_eq!((VGA_640X480_60.cols(), VGA_640X480_60.rows()), (80, 30));
        assert_eq!((VGA_640X400_70.cols(), VGA_640X400_70.rows()), (80, 25));
        assert_eq!(VGA_640X480_60.h_total(), 800);
        assert_eq!(VGA_640X480_60.v_total(), 525);
        // 59,94 Hz i 70,09 Hz
        assert_eq!(VGA_640X480_60.refresh_mhz() / 10, 5994);
        assert_eq!(VGA_640X400_70.refresh_mhz() / 10, 7008);
        assert!(VGA_640X480_60.is_supported() && VGA_640X400_70.is_supported());
    }
}
