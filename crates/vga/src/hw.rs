//! Sprzętowa część sterownika: I2S1 w 8-bitowym trybie LCD, DMA i przerwanie.
//!
//! Konfiguracja rejestrów odpowiada tej, której FabGL używa na płytce
//! TTGO VGA32 (zegar pikseli = APLL / 2, `lcd_tx_wrx2_en`, 8 bitów na próbkę).
//! Funkcje ESP-IDF są zadeklarowane tutaj ręcznie (sygnatury z ESP-IDF 5.3),
//! żeby crate dało się sprawdzić na PC bez ESP-IDF.
//!
//! Przerwanie jest przydzielane na rdzeniu, który woła [`start`]. Wywołuj
//! [`start`] z wątku przypiętego do rdzenia 1, żeby Wi-Fi, Bluetooth i
//! przerwanie klawiatury PS/2 (rdzeń 0) nie opóźniały rysowania.

use crate::dma::{self, EofAction, Segment, RING_LINES};
use crate::render::{render_line_cached, RowCache};
use crate::screen::Screen;
use crate::timing::Timing;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};

mod ffi {
    use core::ffi::c_void;

    pub const MALLOC_CAP_8BIT: u32 = 1 << 2;
    pub const MALLOC_CAP_DMA: u32 = 1 << 3;
    pub const MALLOC_CAP_INTERNAL: u32 = 1 << 11;
    pub const GPIO_MODE_OUTPUT: u32 = 2;
    pub const GPIO_DRIVE_CAP_2: u32 = 2;
    pub const ESP_INTR_FLAG_LEVEL1: i32 = 1 << 1;
    /// `ETS_I2S1_INTR_SOURCE` z `soc/interrupts.h` (ESP32).
    pub const ETS_I2S1_INTR_SOURCE: i32 = 33;
    /// `I2S1O_DATA_OUT0_IDX` z `soc/gpio_sig_map.h` (ESP32).
    pub const I2S1O_DATA_OUT0_IDX: u32 = 166;

    extern "C" {
        pub fn heap_caps_malloc(size: usize, caps: u32) -> *mut c_void;
        pub fn periph_rtc_apll_acquire();
        pub fn periph_rtc_apll_freq_set(expt_freq: u32, real_freq: *mut u32) -> i32;
        pub fn gpio_reset_pin(gpio: i32) -> i32;
        pub fn gpio_set_direction(gpio: i32, mode: u32) -> i32;
        pub fn gpio_set_drive_capability(gpio: i32, strength: u32) -> i32;
        pub fn esp_rom_gpio_connect_out_signal(
            gpio: u32,
            signal: u32,
            out_inv: bool,
            oen_inv: bool,
        );
        pub fn esp_intr_alloc(
            source: i32,
            flags: i32,
            handler: Option<unsafe extern "C" fn(*mut c_void)>,
            arg: *mut c_void,
            ret_handle: *mut *mut c_void,
        ) -> i32;
        pub fn esp_timer_get_time() -> i64;
    }
}

/// Piny VGA. Kolory jako `[LSB, MSB]`.
#[derive(Clone, Copy, Debug)]
pub struct Pins {
    pub red: [u8; 2],
    pub green: [u8; 2],
    pub blue: [u8; 2],
    pub hsync: u8,
    pub vsync: u8,
}

impl Pins {
    /// Kolejność bitów w bajcie piksela (zob. `color`).
    fn by_bit(&self) -> [u8; 8] {
        let p = self;
        [
            p.red[0], p.red[1], p.green[0], p.green[1], p.blue[0], p.blue[1], p.hsync, p.vsync,
        ]
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// Tryb o parametrach, których sterownik nie obsługuje.
    UnsupportedTiming,
    /// Ekran ma mniej komórek niż tryb.
    ScreenTooSmall,
    /// Zabrakło wewnętrznego RAM z dostępem DMA.
    NoMemory,
    /// Nie udało się ustawić zegara APLL (kod błędu ESP-IDF).
    Apll(i32),
    /// Nie udało się przydzielić przerwania (kod błędu ESP-IDF).
    Interrupt(i32),
}

/// Deskryptor DMA (`lldesc_t`): rozmiar, długość, eof i właściciel w jednym słowie.
#[repr(C, align(4))]
struct Lldesc {
    flags: u32,
    buf: u32,
    next: u32,
}

impl Lldesc {
    fn new(buf: *const u8, len: usize, eof: bool) -> Self {
        let len = len as u32 & 0xFFF;
        Lldesc {
            flags: len | (len << 12) | ((eof as u32) << 30) | (1 << 31),
            buf: buf as usize as u32,
            next: 0,
        }
    }
}

/// Stan potrzebny przerwaniu. Tworzony raz i nigdy nie zwalniany.
struct IsrState {
    timing: Timing,
    sync_idle: u8,
    screen: &'static Screen,
    ring: *mut u32,
    words_per_line: usize,
    descs_addr: u32,
    /// Pierwsza linia bieżącej ramki, której jeszcze nie narysowano.
    next_line: AtomicUsize,
    /// Dane bieżącego wiersza tekstu; używa ich tylko przerwanie (i test
    /// szybkości przed jego włączeniem).
    cache: UnsafeCell<RowCache>,
}

/// Liczba przerwań, które przyszły za późno (DMA wysłało nieaktualne linie).
static LATE: AtomicU32 = AtomicU32::new(0);
/// Najdłuższy czas obsługi przerwania w µs.
static MAX_ISR_US: AtomicU32 = AtomicU32::new(0);
/// Liczba wywołań przerwania, narysowanych linii i łączny czas w przerwaniu.
static CALLS: AtomicU32 = AtomicU32::new(0);
static LINES: AtomicU32 = AtomicU32::new(0);
static BUSY_US: AtomicU32 = AtomicU32::new(0);
/// Wynik testu przy starcie: czas narysowania jednej linii w ns.
static BENCH_NS_PER_LINE: AtomicU32 = AtomicU32::new(0);

/// Statystyki sterownika do diagnostyki.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Spóźnione przerwania od startu.
    pub late: u32,
    /// Najdłuższy czas obsługi przerwania w µs.
    pub max_isr_us: u32,
    /// Wywołania przerwania od startu.
    pub calls: u32,
    /// Narysowane linie od startu.
    pub lines: u32,
    /// Łączny czas spędzony w przerwaniu (µs, licznik się zawija).
    pub busy_us: u32,
    /// Test przy starcie: ns na linię (rysowanie poza przerwaniem).
    pub bench_ns_per_line: u32,
}

pub fn stats() -> Stats {
    Stats {
        late: LATE.load(Relaxed),
        max_isr_us: MAX_ISR_US.load(Relaxed),
        calls: CALLS.load(Relaxed),
        lines: LINES.load(Relaxed),
        busy_us: BUSY_US.load(Relaxed),
        bench_ns_per_line: BENCH_NS_PER_LINE.load(Relaxed),
    }
}

/// Uruchomiony sterownik. Obraz działa do wyłączenia zasilania.
pub struct Vga {
    real_pixel_clock_hz: u32,
}

impl Vga {
    /// Rzeczywisty zegar pikseli ustawiony przez APLL.
    pub fn pixel_clock_hz(&self) -> u32 {
        self.real_pixel_clock_hz
    }
}

/// Przydziela bajty w wewnętrznym RAM dostępnym dla DMA.
unsafe fn alloc_dma(bytes: usize) -> Result<*mut u8, Error> {
    let p = ffi::heap_caps_malloc(
        bytes,
        ffi::MALLOC_CAP_DMA | ffi::MALLOC_CAP_INTERNAL | ffi::MALLOC_CAP_8BIT,
    );
    if p.is_null() {
        Err(Error::NoMemory)
    } else {
        Ok(p as *mut u8)
    }
}

/// Ekran w wewnętrznym RAM, czytany przez przerwanie (ma być szybki
/// i nie może leżeć w PSRAM).
pub fn alloc_screen(cols: usize, rows: usize) -> Result<&'static Screen, Error> {
    let n = cols * rows;
    // SAFETY: pamięć jest wyzerowana przed utworzeniem z niej `AtomicU32`
    // (zero to poprawna wartość) i nigdy nie jest zwalniana.
    let cells = unsafe {
        let p = ffi::heap_caps_malloc(n * 4, ffi::MALLOC_CAP_INTERNAL | ffi::MALLOC_CAP_8BIT)
            as *mut AtomicU32;
        if p.is_null() {
            return Err(Error::NoMemory);
        }
        core::ptr::write_bytes(p, 0, n);
        core::slice::from_raw_parts(p, n)
    };
    Ok(alloc::boxed::Box::leak(alloc::boxed::Box::new(
        Screen::new(cells, cols, rows),
    )))
}

/// Uruchamia generowanie obrazu.
///
/// # Safety
/// Wolno wywołać tylko raz. Sterownik przejmuje I2S1, zegar APLL i podane piny.
pub unsafe fn start(timing: Timing, pins: &Pins, screen: &'static Screen) -> Result<Vga, Error> {
    if !timing.is_supported() {
        return Err(Error::UnsupportedTiming);
    }
    if screen.cols() < timing.cols() || screen.rows() < timing.rows() {
        return Err(Error::ScreenTooSmall);
    }
    let sync_idle = timing.sync_idle();
    let width = timing.h_visible as usize;

    // --- bufory ---
    let ring = alloc_dma(RING_LINES * width)?;
    core::ptr::write_bytes(ring, sync_idle, RING_LINES * width);
    let copy = |data: &[u8]| -> Result<*const u8, Error> {
        let p = alloc_dma(data.len())?;
        core::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        Ok(p as *const u8)
    };
    let hblank = copy(&dma::hblank_buffer(&timing, false))?;
    let vblank = [
        copy(&dma::vblank_buffer(&timing, false))?,
        copy(&dma::vblank_buffer(&timing, true))?,
    ];

    // --- deskryptory: zapętlona lista jednej ramki ---
    let plan = dma::plan(&timing);
    let descs = alloc_dma(plan.len() * core::mem::size_of::<Lldesc>())? as *mut Lldesc;
    for (i, d) in plan.iter().enumerate() {
        let (buf, len) = match d.segment {
            Segment::Active { line } => (
                ring.add((line as usize % RING_LINES) * width) as *const u8,
                width,
            ),
            Segment::HBlank => (hblank, timing.h_blank()),
            Segment::VBlank { vsync } => (vblank[vsync as usize], timing.h_total()),
        };
        descs.add(i).write(Lldesc::new(buf, len, d.eof));
    }
    for i in 0..plan.len() {
        (*descs.add(i)).next = descs.add((i + 1) % plan.len()) as usize as u32;
    }

    // --- piny: bity bajtu piksela przez matrycę GPIO na wyjścia I2S1 ---
    for (bit, pin) in pins.by_bit().iter().enumerate() {
        let pin = *pin as i32;
        ffi::gpio_reset_pin(pin);
        ffi::gpio_set_direction(pin, ffi::GPIO_MODE_OUTPUT);
        ffi::gpio_set_drive_capability(pin, ffi::GPIO_DRIVE_CAP_2);
        ffi::esp_rom_gpio_connect_out_signal(
            pin as u32,
            ffi::I2S1O_DATA_OUT0_IDX + bit as u32,
            false,
            false,
        );
    }

    // --- I2S1 ---
    let dport = &*esp32::DPORT::ptr();
    dport
        .perip_clk_en()
        .modify(|_, w| w.i2s1_clk_en().set_bit());
    dport.perip_rst_en().modify(|_, w| w.i2s1_rst().set_bit());
    dport.perip_rst_en().modify(|_, w| w.i2s1_rst().clear_bit());

    let i2s = &*esp32::I2S1::ptr();
    i2s.conf().modify(|_, w| w.tx_reset().set_bit());
    i2s.conf().modify(|_, w| w.tx_reset().clear_bit());
    i2s.lc_conf().modify(|_, w| w.out_rst().set_bit());
    i2s.lc_conf().modify(|_, w| w.out_rst().clear_bit());
    i2s.conf().modify(|_, w| w.tx_fifo_reset().set_bit());
    i2s.conf().modify(|_, w| w.tx_fifo_reset().clear_bit());

    // Tryb LCD, każda próbka 8-bitowa wysyłana raz na takt zegara pikseli.
    i2s.conf2()
        .write_with_zero(|w| w.lcd_en().set_bit().lcd_tx_wrx2_en().set_bit());
    i2s.sample_rate_conf()
        .write_with_zero(|w| w.tx_bits_mod().bits(8).tx_bck_div_num().bits(1));
    // Zegar I2S = APLL / (2 + b/a) = APLL / 2.
    i2s.clkm_conf().write_with_zero(|w| {
        w.clkm_div_num()
            .bits(2)
            .clkm_div_a()
            .bits(1)
            .clkm_div_b()
            .bits(0)
    });
    i2s.fifo_conf().write_with_zero(|w| {
        w.tx_fifo_mod_force_en()
            .set_bit()
            .tx_fifo_mod()
            .bits(1)
            .tx_data_num()
            .bits(32)
            .dscr_en()
            .set_bit()
    });
    i2s.conf1().write_with_zero(|w| w.tx_pcm_bypass().set_bit());
    i2s.conf_chan().write_with_zero(|w| w.tx_chan_mod().bits(1));
    i2s.conf().modify(|_, w| w.tx_right_first().set_bit());
    i2s.timing().write_with_zero(|w| w);

    // APLL na dwukrotność zegara pikseli.
    ffi::periph_rtc_apll_acquire();
    let mut real_apll = 0u32;
    let err = ffi::periph_rtc_apll_freq_set(timing.pixel_clock_hz * 2, &mut real_apll);
    if err != 0 {
        return Err(Error::Apll(err));
    }
    i2s.clkm_conf().modify(|_, w| w.clka_ena().set_bit());

    // DMA.
    i2s.lc_conf()
        .modify(|_, w| w.ahbm_rst().set_bit().ahbm_fifo_rst().set_bit());
    i2s.lc_conf()
        .modify(|_, w| w.ahbm_rst().clear_bit().ahbm_fifo_rst().clear_bit());
    i2s.lc_conf()
        .write_with_zero(|w| w.out_data_burst_en().set_bit().outdscr_burst_en().set_bit());

    // Przerwanie out_eof.
    let state = alloc::boxed::Box::leak(alloc::boxed::Box::new(IsrState {
        timing,
        sync_idle,
        screen,
        ring: ring as *mut u32,
        words_per_line: width / 4,
        descs_addr: descs as usize as u32,
        next_line: AtomicUsize::new(timing.v_visible as usize),
        cache: UnsafeCell::new(RowCache::new()),
    }));
    // Test szybkości: cała ramka narysowana zwykłym wywołaniem (DMA jeszcze
    // nie działa, pierścień i tak zostanie nadpisany).
    {
        let visible = timing.v_visible as usize;
        render_lines(state, 0, RING_LINES); // rozgrzanie
        let t0 = ffi::esp_timer_get_time();
        render_lines(state, 0, visible);
        let dt = (ffi::esp_timer_get_time() - t0) as u32;
        BENCH_NS_PER_LINE.store(dt * 1000 / visible as u32, Relaxed);
    }
    i2s.int_clr().write(|w| w.bits(u32::MAX));
    let mut handle = core::ptr::null_mut();
    let err = ffi::esp_intr_alloc(
        ffi::ETS_I2S1_INTR_SOURCE,
        ffi::ESP_INTR_FLAG_LEVEL1,
        Some(isr),
        state as *mut IsrState as *mut c_void,
        &mut handle,
    );
    if err != 0 {
        return Err(Error::Interrupt(err));
    }
    i2s.int_ena().write_with_zero(|w| w.out_eof().set_bit());

    // Start.
    i2s.out_link().write_with_zero(|w| {
        w.outlink_addr()
            .bits(descs as usize as u32 & 0xF_FFFF)
            .outlink_start()
            .set_bit()
    });
    i2s.conf().modify(|_, w| w.tx_start().set_bit());

    Ok(Vga {
        real_pixel_clock_hz: real_apll / 2,
    })
}

/// Rysuje linie `from..upto` do pierścienia (w IRAM, jak przerwanie).
#[link_section = ".iram1.espterm_vga_render"]
#[inline(never)]
unsafe fn render_lines(st: &IsrState, from: usize, upto: usize) {
    let cache = &mut *st.cache.get();
    for y in from..upto {
        let line = core::slice::from_raw_parts_mut(
            st.ring.add((y % RING_LINES) * st.words_per_line),
            st.words_per_line,
        );
        render_line_cached(st.screen, y, st.sync_idle, line, cache);
    }
}

/// Przerwanie: dorysowuje brakujące linie do pierścienia.
///
/// Kod jest w IRAM, a dane, które czyta (font, maski, komórki ekranu,
/// pierścień), w wewnętrznym RAM: chybienia cache flasha i PSRAM
/// kosztowały kilka µs na znak, a linię trzeba narysować w 32 µs.
#[link_section = ".iram1.espterm_vga_isr"]
unsafe extern "C" fn isr(arg: *mut c_void) {
    let t0 = ffi::esp_timer_get_time();
    let st = &*(arg as *const IsrState);
    let i2s = &*esp32::I2S1::ptr();
    let status = i2s.int_st().read();
    i2s.int_clr().write(|w| w.bits(status.bits()));
    if status.out_eof().bit_is_clear() {
        return;
    }
    let addr = i2s.out_eof_des_addr().read().bits();
    let index = (addr.wrapping_sub(st.descs_addr) as usize) / core::mem::size_of::<Lldesc>();
    let (from, upto) = match dma::eof_action(&st.timing, index) {
        EofAction::Render { done, upto } => {
            let from = st.next_line.load(Relaxed);
            if from <= done {
                LATE.fetch_add(1, Relaxed);
            }
            (from, upto)
        }
        EofAction::FrameStart { upto } => {
            st.screen.next_frame();
            (0, upto)
        }
    };
    render_lines(st, from, upto);
    st.next_line.store(from.max(upto), Relaxed);
    let us = (ffi::esp_timer_get_time() - t0) as u32;
    CALLS.fetch_add(1, Relaxed);
    LINES.fetch_add(upto.saturating_sub(from) as u32, Relaxed);
    BUSY_US.fetch_add(us, Relaxed);
    if us > MAX_ISR_US.load(Relaxed) {
        MAX_ISR_US.store(us, Relaxed);
    }
}
