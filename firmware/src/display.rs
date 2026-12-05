//! Wyjście obrazu: monitor VGA, a gdy sterownik się nie uruchomi, konsola USB.

use std::time::{Duration, Instant};
use term_core::Terminal;

pub trait Display {
    /// Przenosi zmiany z terminala na ekran.
    fn render(&mut self, term: &mut Terminal);
}

/// Monitor VGA: przerwanie rysuje obraz z bufora znaków, tu tylko go aktualizujemy.
pub struct VgaDisplay {
    screen: &'static vga::Screen,
    stats: vga::hw::Stats,
    last_stats: Instant,
}

impl VgaDisplay {
    /// Uruchamia sterownik VGA na rdzeniu 1.
    pub fn start(timing: vga::Timing) -> anyhow::Result<Self> {
        use esp_idf_svc::hal::cpu::Core;
        use esp_idf_svc::hal::task::thread::ThreadSpawnConfiguration;

        let screen = vga::hw::alloc_screen(timing.cols(), timing.rows())
            .map_err(|e| anyhow::anyhow!("VGA: {e:?}"))?;
        // Przerwanie trafia na rdzeń, który woła `start`, więc robimy to
        // z krótkiego wątku przypiętego do rdzenia 1.
        ThreadSpawnConfiguration {
            name: Some(c"vga-init"),
            pin_to_core: Some(Core::Core1),
            ..Default::default()
        }
        .set()?;
        let result = std::thread::spawn(move || unsafe {
            vga::hw::start(timing, &crate::board::VGA_PINS, screen).map(|v| v.pixel_clock_hz())
        })
        .join();
        ThreadSpawnConfiguration::default().set()?;
        let clock = result
            .map_err(|_| anyhow::anyhow!("VGA: wątek startowy zakończył się paniką"))?
            .map_err(|e| anyhow::anyhow!("VGA: {e:?}"))?;
        extern "C" {
            /// Funkcja ROM: bieżące taktowanie CPU w MHz.
            fn ets_get_cpu_frequency() -> u32;
        }
        log::info!(
            "VGA {} uruchomione, zegar pikseli {clock} Hz, CPU {} MHz",
            timing.name,
            unsafe { ets_get_cpu_frequency() }
        );
        Ok(VgaDisplay {
            screen,
            stats: vga::hw::stats(),
            last_stats: Instant::now(),
        })
    }
}

impl Display for VgaDisplay {
    fn render(&mut self, term: &mut Terminal) {
        self.screen.update(term);
        // Diagnostyka: co 5 s, gdy przerwanie VGA nie nadążyło.
        let dt = self.last_stats.elapsed();
        if dt >= Duration::from_secs(5) {
            self.last_stats = Instant::now();
            let s = vga::hw::stats();
            let p = self.stats;
            if s.late != p.late || p.calls == 0 {
                let secs = dt.as_secs_f32();
                let lines = s.lines.wrapping_sub(p.lines);
                let busy = s.busy_us.wrapping_sub(p.busy_us);
                log::warn!(
                    "VGA: {:.0} przerwań/s, {:.0} linii/s (potrzeba 28800), {:.1} µs/linię \
                     w przerwaniu, test {:.1} µs/linię, zajętość rdzenia {:.0}%, \
                     spóźnione {} (razem), najdłuższe {} µs",
                    s.calls.wrapping_sub(p.calls) as f32 / secs,
                    lines as f32 / secs,
                    busy as f32 / lines.max(1) as f32,
                    s.bench_ns_per_line as f32 / 1000.0,
                    busy as f32 / (secs * 10_000.0),
                    s.late,
                    s.max_isr_us
                );
            }
            self.stats = s;
        }
    }
}

/// Zastępczy „ekran” na konsoli USB: wypisuje zmienione wiersze.
pub struct LogDisplay {
    last: Instant,
}

impl LogDisplay {
    pub fn new() -> Self {
        LogDisplay {
            last: Instant::now(),
        }
    }
}

impl Display for LogDisplay {
    fn render(&mut self, term: &mut Terminal) {
        // Nie częściej niż 5 razy na sekundę, żeby nie zalać konsoli.
        if self.last.elapsed() < Duration::from_millis(200) {
            return;
        }
        self.last = Instant::now();
        for row in 0..term.rows() {
            if term.take_dirty(row) {
                let text: String = term.view_line(row).iter().map(|c| c.ch).collect();
                println!("|{row:2}| {}", text.trim_end());
            }
        }
        if let Some(title) = term.take_title() {
            println!("[tytuł] {title}");
        }
    }
}
