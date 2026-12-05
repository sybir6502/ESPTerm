//! Wejście z klawiatury.
//!
//! Docelowo: klawiatura PS/2 (etap 1 planu). Do tego czasu klawiaturą jest
//! konsola USB: bajty z monitora (`espflash monitor`) idą prosto na łącze.

use std::io::Read;

pub struct ConsoleInput;

impl ConsoleInput {
    pub fn new() -> Self {
        // Odczyt stdin bez blokowania pętli głównej.
        unsafe {
            esp_idf_svc::sys::fcntl(
                0,
                esp_idf_svc::sys::F_SETFL as i32,
                esp_idf_svc::sys::O_NONBLOCK as i32,
            );
        }
        ConsoleInput
    }

    /// Dopisuje do `out` bajty wpisane od ostatniego wywołania.
    pub fn poll(&mut self, out: &mut Vec<u8>) {
        let mut buf = [0u8; 64];
        if let Ok(n) = std::io::stdin().read(&mut buf) {
            out.extend_from_slice(&buf[..n]);
        }
    }
}
