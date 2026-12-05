//! Układ deskryptorów DMA dla jednej ramki.
//!
//! Linia widoczna to dwa deskryptory: 640 bajtów z pierścienia linii
//! (rysowanych przez przerwanie) i stała część wygaszania poziomego
//! (front porch, impuls HSYNC, back porch). Linia wygaszania pionowego
//! to jeden deskryptor ze stałym buforem. Lista jest zapętlona.
//!
//! Przerwanie `out_eof` przychodzi na początku co ósmej linii widocznej
//! (wtedy rysuje 8 linii do przodu) i na końcu ramki (wtedy rysuje linie
//! 0–7 następnej ramki).

use crate::color::{HSYNC, VSYNC};
use crate::timing::Timing;
use alloc::vec::Vec;

/// Liczba linii w pierścieniu i połowa, rysowana na jedno przerwanie.
pub const RING_LINES: usize = 16;
pub const HALF: usize = RING_LINES / 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Segment {
    /// Widoczna część linii `line` (z pierścienia).
    Active { line: u16 },
    /// Wygaszanie poziome po linii widocznej.
    HBlank,
    /// Cała linia wygaszania pionowego; `vsync` = trwa impuls VSYNC.
    VBlank { vsync: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Desc {
    pub segment: Segment,
    /// Zgłoś przerwanie `out_eof` po tym deskryptorze.
    pub eof: bool,
}

/// Co ma zrobić przerwanie po deskryptorze z flagą eof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EofAction {
    /// Narysuj linie `from..from+HALF` (te poza ekranem są pomijane).
    Render { from: usize },
    /// Koniec ramki: zwiększ licznik ramek i narysuj linie 0..HALF.
    FrameEnd,
}

/// Lista deskryptorów jednej ramki.
pub fn plan(t: &Timing) -> Vec<Desc> {
    let mut v = Vec::with_capacity(t.v_visible as usize * 2 + t.v_total() - t.v_visible as usize);
    for y in 0..t.v_visible {
        v.push(Desc {
            segment: Segment::Active { line: y },
            eof: y as usize % HALF == 0,
        });
        v.push(Desc {
            segment: Segment::HBlank,
            eof: false,
        });
    }
    let blank = |vsync| Desc {
        segment: Segment::VBlank { vsync },
        eof: false,
    };
    v.extend((0..t.v_front).map(|_| blank(false)));
    v.extend((0..t.v_sync).map(|_| blank(true)));
    v.extend((0..t.v_back).map(|_| blank(false)));
    if let Some(last) = v.last_mut() {
        last.eof = true;
    }
    v
}

/// Akcja dla deskryptora o indeksie `index` (zgodnie z [`plan`]).
#[inline(always)]
pub fn eof_action(t: &Timing, index: usize) -> EofAction {
    let visible = t.v_visible as usize;
    if index < visible * 2 {
        EofAction::Render {
            from: index / 2 + HALF,
        }
    } else {
        EofAction::FrameEnd
    }
}

/// Bufor wygaszania poziomego (`h_blank` bajtów) w kolejności bajtów I2S.
pub fn hblank_buffer(t: &Timing, vsync_active: bool) -> Vec<u8> {
    blank_line(t, 0, vsync_active)
}

/// Bufor całej linii wygaszania pionowego (`h_total` bajtów).
pub fn vblank_buffer(t: &Timing, vsync_active: bool) -> Vec<u8> {
    blank_line(t, t.h_visible as usize, vsync_active)
}

/// Linia: `black` czarnych pikseli, potem front porch, HSYNC, back porch.
fn blank_line(t: &Timing, black: usize, vsync_active: bool) -> Vec<u8> {
    let idle = t.sync_idle();
    let vs = if vsync_active {
        (idle ^ VSYNC) & VSYNC
    } else {
        idle & VSYNC
    };
    let h_idle = idle & HSYNC;
    let h_active = (idle ^ HSYNC) & HSYNC;
    let mut logical = Vec::with_capacity(black + t.h_blank());
    logical.extend((0..black).map(|_| h_idle | vs));
    logical.extend((0..t.h_front).map(|_| h_idle | vs));
    logical.extend((0..t.h_sync).map(|_| h_active | vs));
    logical.extend((0..t.h_back).map(|_| h_idle | vs));
    // Zamiana kolejności bajtów w słowach (I2S wysyła 2, 3, 0, 1).
    (0..logical.len()).map(|i| logical[i ^ 2]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timing::{VGA_640X400_70, VGA_640X480_60};

    fn bytes(t: &Timing, d: &Desc) -> usize {
        match d.segment {
            Segment::Active { .. } => t.h_visible as usize,
            Segment::HBlank => t.h_blank(),
            Segment::VBlank { .. } => t.h_total(),
        }
    }

    #[test]
    fn frame_has_exact_size() {
        for t in [VGA_640X480_60, VGA_640X400_70] {
            let p = plan(&t);
            let total: usize = p.iter().map(|d| bytes(&t, d)).sum();
            assert_eq!(total, t.h_total() * t.v_total(), "{}", t.name);
            let vsync = p
                .iter()
                .filter(|d| d.segment == Segment::VBlank { vsync: true })
                .count();
            assert_eq!(vsync, t.v_sync as usize);
        }
    }

    #[test]
    #[allow(clippy::needless_range_loop)]
    fn eof_schedule_renders_every_line_once_ahead_of_time() {
        let t = VGA_640X480_60;
        let p = plan(&t);
        let mut rendered = std::vec![None; t.v_visible as usize];
        // Kolejność w ramce: najpierw FrameEnd z poprzedniej ramki.
        let mut events = std::vec![(usize::MAX, EofAction::FrameEnd)];
        for (i, d) in p.iter().enumerate() {
            if d.eof {
                events.push((i, eof_action(&t, i)));
            }
        }
        events.pop(); // FrameEnd tej ramki dotyczy już następnej
        for (i, ev) in events {
            let (from, at_line) = match ev {
                EofAction::FrameEnd => (0, -1i64),
                EofAction::Render { from } => (from, (i / 2) as i64),
            };
            for y in from..(from + HALF).min(t.v_visible as usize) {
                assert!(rendered[y].is_none(), "linia {y} rysowana dwa razy");
                // Rysowanie musi być co najmniej HALF linii przed wyświetleniem,
                // a linia nie może nadpisać slotu pierścienia jeszcze wyświetlanego.
                assert!(y as i64 - at_line >= HALF as i64 || at_line < 0);
                assert!(y as i64 - at_line < RING_LINES as i64);
                rendered[y] = Some(at_line);
            }
        }
        assert!(rendered.iter().all(Option::is_some));
    }

    #[test]
    fn blank_buffers() {
        let t = VGA_640X480_60;
        let unswizzle =
            |b: &[u8]| -> std::vec::Vec<u8> { (0..b.len()).map(|i| b[i ^ 2]).collect() };
        let h = unswizzle(&hblank_buffer(&t, false));
        assert_eq!(h.len(), 160);
        // Ujemna polaryzacja: spoczynek = 1, impuls = 0.
        assert_eq!(h[0], HSYNC | VSYNC);
        assert_eq!(h[16], VSYNC);
        assert_eq!(h[16 + 95], VSYNC);
        assert_eq!(h[16 + 96], HSYNC | VSYNC);
        let v = unswizzle(&vblank_buffer(&t, true));
        assert_eq!(v.len(), 800);
        assert_eq!(v[0], HSYNC);
        assert_eq!(v[640 + 16], 0);
        // 640x400: VSYNC dodatni.
        let v = unswizzle(&vblank_buffer(&VGA_640X400_70, true));
        assert_eq!(v[0], HSYNC | VSYNC);
    }
}
