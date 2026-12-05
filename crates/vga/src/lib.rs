//! Sterownik VGA w trybie tekstowym dla ESP32 (płytka TTGO VGA32).
//!
//! Obraz powstaje bez bufora ramki: DMA wysyła przez I2S1 (8-bitowy tryb
//! równoległy) kolejne linie z małego pierścienia 16 linii, a przerwanie
//! rysuje na bieżąco następne linie z bufora znaków. Pamięć: około 10 KB
//! na bufor znaków 80×30, 10 KB na pierścień linii i 12 KB na deskryptory DMA.
//!
//! Wszystko poza modułem `hw` jest niezależne od sprzętu i testowane na PC.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod color;
pub mod dma;
pub mod font;
#[allow(clippy::unreadable_literal)]
mod font_data;
pub mod render;
pub mod screen;
pub mod timing;

#[cfg(feature = "hw")]
pub mod hw;

pub use screen::{CursorShape, Screen};
pub use timing::Timing;
