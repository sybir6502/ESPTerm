//! Wejście: klawiatura PS/2 i (zawsze) konsola USB.

use ps2::{ByteQueue, KeyInput, Keyboard, Layout};
use std::io::Read;

/// Klawiatura PS/2 podłączona do gniazda „KBD”.
pub struct Ps2Input {
    queue: &'static ByteQueue<{ ps2::hw::QUEUE_SIZE }>,
    keyboard: Keyboard,
    /// Stan lampek wysłany do klawiatury (Num, Caps); `None` = jeszcze nie.
    leds: Option<(bool, bool)>,
    /// Czy klawiatura cokolwiek przysłała (jeśli nie, ponowimy RESET).
    heard: bool,
    started: std::time::Instant,
    reset_retries: u8,
    /// Diagnostyka przez pierwsze 30 s: kiedy następny raport, ile bajtów
    /// już wypisano.
    next_report: std::time::Duration,
    logged_bytes: u32,
}

impl Ps2Input {
    pub fn start(layout: Layout) -> anyhow::Result<Self> {
        let queue =
            unsafe { ps2::hw::start(crate::board::PS2_KBD_CLK, crate::board::PS2_KBD_DATA) }
                .map_err(|e| anyhow::anyhow!("PS/2: błąd ESP-IDF {:#x}", e.0))?;
        reset_keyboard();
        Ok(Ps2Input {
            queue,
            keyboard: Keyboard::new(layout),
            leds: None,
            heard: false,
            started: std::time::Instant::now(),
            reset_retries: 0,
            next_report: std::time::Duration::from_secs(1),
            logged_bytes: 0,
        })
    }

    pub fn set_layout(&mut self, layout: Layout) {
        self.keyboard.set_layout(layout);
    }

    /// Dopisuje naciśnięte klawisze do `out`.
    pub fn poll(&mut self, out: &mut Vec<KeyInput>) {
        let mut got = false;
        while let Some(b) = self.queue.pop() {
            got = true;
            self.heard = true;
            if self.logged_bytes < 24 {
                self.logged_bytes += 1;
                log::info!("PS/2: bajt {b:#04x}");
            }
            if b == 0xAA {
                // Klawiatura po autoteście (włączenie albo RESET): lampki
                // trzeba ustawić od nowa.
                log::info!("PS/2: klawiatura gotowa");
                self.leds = None;
            }
            if let Some(k) = self.keyboard.process_byte(b) {
                out.push(k);
            }
        }
        // Cisza po starcie: klawiatura mogła jeszcze robić autotest albo
        // przejściówka USB→PS/2 włączyła ją później. Ponów RESET (2 razy).
        if !self.heard
            && self.reset_retries < 2
            && self.started.elapsed()
                > std::time::Duration::from_secs(2 + 2 * self.reset_retries as u64)
        {
            self.reset_retries += 1;
            reset_keyboard();
        }
        let t = self.started.elapsed();
        if t >= self.next_report && t.as_secs() < 30 {
            self.next_report = t + std::time::Duration::from_secs(5);
            let (edges, bytes, errors) = ps2::hw::stats();
            let lines = match ps2::hw::line_levels() {
                Some((c, d)) => format!("zegar={} dane={}", c as u8, d as u8),
                None => "?".into(),
            };
            log::info!(
                "PS/2: impulsy zegara {edges}, bajty {bytes}, błędne ramki {errors}, linie: {lines}"
            );
        }
        // Lampki Num/Caps Lock, gdy stan się zmienił.
        let locks = self.keyboard.locks();
        if got && self.leds != Some(locks) {
            self.leds = Some(locks);
            if let Err(e) = ps2::hw::set_leds(false, locks.0, locks.1) {
                log::warn!("PS/2: lampki: {e:?}");
            }
        }
    }
}

/// Polecenie RESET: klawiatura odpowiada 0xFA, a po autoteście (~0,5 s) 0xAA.
/// Klawiatury dwutrybowe (USB z przejściówką na PS/2) często milczą, dopóki
/// go nie dostaną.
fn reset_keyboard() {
    match ps2::hw::send(0xFF) {
        Ok(()) => log::info!("PS/2: wysłano RESET do klawiatury"),
        Err(e) => log::warn!("PS/2: klawiatura nie przyjęła RESET ({e:?}); podłączona?"),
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
