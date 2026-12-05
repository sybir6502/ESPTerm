//! Układ deskryptorów DMA dla jednej ramki.
//!
//! Linia widoczna to dwa deskryptory: 640 bajtów z pierścienia linii
//! (rysowanych przez przerwanie) i stała część wygaszania poziomego
//! (front porch, impuls HSYNC, back porch). Linia wygaszania pionowego
//! to jeden deskryptor ze stałym buforem. Lista jest zapętlona.
//!
//! Przerwanie `out_eof` przychodzi po pobraniu przez DMA co ósmej linii
//! widocznej i po pierwszej linii wygaszania pionowego. Przerwanie rysuje
//! wtedy wszystkie brakujące linie, jak najdalej do przodu, ale nie nadpisuje
//! linii, których DMA jeszcze nie wysłało. Dzięki temu ma zapas ok. 22 linii
//! (0,7 ms) na opóźnienie, a spóźnione lub połączone przerwanie nadrabia
//! zaległe linie zamiast je pomijać. Linie 0–30 następnej ramki są rysowane
//! na początku wygaszania pionowego, na co jest 45 linii czasu.

use crate::color::{HSYNC, VSYNC};
use crate::timing::Timing;
use alloc::vec::Vec;

/// Liczba linii w pierścieniu.
pub const RING_LINES: usize = 32;
/// Co ile linii widocznych przychodzi przerwanie.
pub const EOF_EVERY: usize = 8;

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
    /// DMA pobrało linię `done`: dorysuj brakujące linie do `upto` (bez niej).
    /// Linie `<= done` narysowane dopiero teraz zostały już wysłane nieaktualne.
    Render { done: usize, upto: usize },
    /// Początek wygaszania pionowego: zwiększ licznik ramek i narysuj linie
    /// `0..upto` następnej ramki.
    FrameStart { upto: usize },
}

/// Lista deskryptorów jednej ramki.
pub fn plan(t: &Timing) -> Vec<Desc> {
    let mut v = Vec::with_capacity(t.v_visible as usize * 2 + t.v_total() - t.v_visible as usize);
    for y in 0..t.v_visible {
        v.push(Desc {
            segment: Segment::Active { line: y },
            eof: y as usize % EOF_EVERY == 0,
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
    let first_blank = v.len();
    v.extend((0..t.v_front).map(|_| blank(false)));
    v.extend((0..t.v_sync).map(|_| blank(true)));
    v.extend((0..t.v_back).map(|_| blank(false)));
    v[first_blank].eof = true;
    v
}

/// Akcja dla deskryptora o indeksie `index` (zgodnie z [`plan`]).
///
/// Linia `y` trafia do miejsca `y % RING_LINES` pierścienia, więc wolno ją
/// narysować, gdy DMA pobrało już linię `y - RING_LINES`. Zostawiamy jedno
/// miejsce zapasu na dane, które DMA mogło już wczytać do FIFO.
#[inline(always)]
pub fn eof_action(t: &Timing, index: usize) -> EofAction {
    let visible = t.v_visible as usize;
    if index < visible * 2 {
        let line = index / 2;
        EofAction::Render {
            done: line,
            upto: (line + RING_LINES - 1).min(visible),
        }
    } else {
        EofAction::FrameStart {
            upto: (RING_LINES - 1).min(visible),
        }
    }
}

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

    /// Symulacja ISR bez opóźnień przez dwie ramki: każda linia ramki 1
    /// jest narysowana dokładnie raz, zanim DMA zacznie ją wysyłać, i żadne
    /// rysowanie nie nadpisuje linii, której DMA jeszcze nie pobrało.
    #[test]
    fn eof_schedule_renders_every_line_once_ahead_of_time() {
        for t in [VGA_640X480_60, VGA_640X400_70] {
            let visible = t.v_visible as usize;
            let p = plan(&t);
            let mut rendered = std::vec![0u32; visible];
            let mut next = visible;
            for frame in 0..2 {
                let mut sent: Option<usize> = None; // ostatnia pobrana linia tej ramki
                for (i, d) in p.iter().enumerate() {
                    if let Segment::Active { line } = d.segment {
                        let line = line as usize;
                        if frame == 1 {
                            assert!(next > line, "{}: linia {line} nienarysowana", t.name);
                        }
                        sent = Some(line);
                    }
                    if !d.eof {
                        continue;
                    }
                    let (range, count) = match eof_action(&t, i) {
                        EofAction::Render { done, upto } => {
                            assert_eq!(Some(done), sent);
                            for y in next..upto {
                                // miejsce y % RING zajmowała linia y - RING
                                if let Some(prev) = y.checked_sub(RING_LINES) {
                                    assert!(prev < done, "{}: {y} nadpisuje {prev}", t.name);
                                }
                            }
                            let r = next..upto.max(next);
                            next = next.max(upto);
                            (r, frame == 1)
                        }
                        EofAction::FrameStart { upto } => {
                            assert_eq!(sent, Some(visible - 1));
                            next = upto;
                            (0..upto, frame == 0)
                        }
                    };
                    if count {
                        for y in range {
                            rendered[y] += 1;
                        }
                    }
                }
            }
            assert!(rendered.iter().all(|&n| n == 1), "{}: {rendered:?}", t.name);
        }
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
