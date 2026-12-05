//! Rdzeń emulatora terminala dla smart terminala VGA32.
//!
//! Crate jest `no_std` (wymaga tylko `alloc`), więc ten sam kod działa
//! na ESP32 i w testach na PC. Nie wie nic o VGA, UART ani SSH:
//! przyjmuje bajty z dowolnego transportu ([`Terminal::feed`]) i utrzymuje
//! siatkę komórek ([`Cell`]), którą sterownik ekranu rysuje.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate std;

mod cell;
mod codepage_tables;
mod encoding;
mod grid;
mod keys;
mod terminal;

pub use cell::{Attrs, Cell, Color};
pub use encoding::{Codepage, Encoding};
pub use grid::Grid;
pub use keys::{BackspaceKey, EnterKey, Key, KeyEncoder, Mods};
pub use terminal::{CursorStyle, Modes, Terminal};
