//! Sesje terminala: definicje, walidacja i przechowywanie w plikach TOML.
//!
//! Układ plików na karcie SD (katalog główny konfigurowalny, domyślnie
//! `/sdcard/vga32term`):
//!
//! ```text
//! vga32term/
//! ├── config.toml          ustawienia ogólne: Wi-Fi, klawiatura, sesja startowa
//! ├── sessions/
//! │   ├── router.toml      jeden plik = jedna sesja
//! │   └── serwer-ssh.toml
//! └── keys/                klucze prywatne SSH (np. id_ed25519)
//! ```
//!
//! Na ESP32 karta SD jest zamontowana przez VFS ESP-IDF, więc zwykłe
//! `std::fs` działa bez zmian i ten sam kod da się testować na PC.

mod config;
mod model;
mod store;

pub use config::{Config, KeyboardLayout, WifiNetwork};
pub use model::{
    BluetoothRole, BluetoothSettings, DataBits, FlowControl, Parity, SerialSettings, Session,
    SshAuth, SshSettings, StopBits, TelnetSettings, TerminalSettings, Transport, ValidationError,
    BAUD_RANGE, STANDARD_BAUD_RATES,
};
pub use store::{slugify, SessionEntry, Store, StoreError};
