//! Ekrany terminala niezależne od sprzętu: menu sesji i edytory ustawień.
//!
//! Ekrany rysują się przez sekwencje ANSI podawane do [`term_core::Terminal`],
//! więc działają na każdym wyjściu, które umie pokazać terminal (monitor VGA,
//! podgląd na PC), i da się je testować bez płytki.

pub mod config_form;
pub mod console;
pub mod form;
pub mod menu;
pub mod session_form;

pub use config_form::ConfigForm;
pub use console::ConsoleKeys;
pub use form::{Editor, EditorAction, Form};
pub use menu::{describe_transport, Action, Entry, Menu};
pub use session_form::SessionForm;
