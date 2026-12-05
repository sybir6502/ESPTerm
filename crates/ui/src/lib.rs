//! Ekrany terminala niezależne od sprzętu.
//!
//! Ekrany rysują się przez sekwencje ANSI podawane do [`term_core::Terminal`],
//! więc działają na każdym wyjściu, które umie pokazać terminal (monitor VGA,
//! podgląd na PC), i da się je testować bez płytki.

pub mod console;
pub mod menu;

pub use console::ConsoleKeys;
pub use menu::{describe_transport, Action, Entry, Menu};
