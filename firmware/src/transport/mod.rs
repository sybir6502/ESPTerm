//! Wspólny interfejs łącza: UART, Bluetooth SPP, telnet, SSH.

pub mod bluetooth;
pub mod serial;
pub mod ssh;

/// Łącze, z którym rozmawia terminal.
pub trait Transport {
    /// Odczytuje dostępne bajty, czekając najwyżej `timeout_ms`.
    /// Zwraca 0, gdy nic nie przyszło.
    fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> anyhow::Result<usize>;

    /// Wysyła wszystkie bajty.
    fn write_all(&mut self, data: &[u8]) -> anyhow::Result<()>;

    /// Krótki opis do paska stanu, np. „UART 115200 8N1”.
    fn describe(&self) -> String;

    /// Zmiana stanu łącza do pokazania na ekranie (np. „połączono z …”).
    fn take_status(&mut self) -> Option<String> {
        None
    }
}
