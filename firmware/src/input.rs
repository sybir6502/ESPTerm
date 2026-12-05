//! Wejście: klawiatura PS/2 i (zawsze) konsola USB.

use ps2::{ByteQueue, KeyInput, Keyboard, Layout};
use std::io::Read;

/// Klawiatura PS/2 podłączona do gniazda „KBD”.
pub struct Ps2Input {
    queue: &'static ByteQueue<{ ps2::hw::QUEUE_SIZE }>,
    keyboard: Keyboard,
}

impl Ps2Input {
    pub fn start(layout: Layout) -> anyhow::Result<Self> {
        let queue =
            unsafe { ps2::hw::start(crate::board::PS2_KBD_CLK, crate::board::PS2_KBD_DATA) }
                .map_err(|e| anyhow::anyhow!("PS/2: błąd ESP-IDF {:#x}", e.0))?;
        Ok(Ps2Input {
            queue,
            keyboard: Keyboard::new(layout),
        })
    }

    #[allow(dead_code)] // użyje jej menu konfiguracyjne (etap 2)
    pub fn set_layout(&mut self, layout: Layout) {
        self.keyboard.set_layout(layout);
    }

    /// Dopisuje naciśnięte klawisze do `out`.
    pub fn poll(&mut self, out: &mut Vec<KeyInput>) {
        while let Some(b) = self.queue.pop() {
            if let Some(k) = self.keyboard.process_byte(b) {
                out.push(k);
            }
        }
    }
}

/// Konsola USB (monitor `espflash`): bajty idą prosto na łącze.
/// Przydaje się do testów bez klawiatury.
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

    pub fn poll(&mut self, out: &mut Vec<u8>) {
        let mut buf = [0u8; 64];
        if let Ok(n) = std::io::stdin().read(&mut buf) {
            out.extend_from_slice(&buf[..n]);
        }
    }
}
