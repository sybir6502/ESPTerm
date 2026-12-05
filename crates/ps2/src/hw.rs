//! Odbiór z klawiatury PS/2 przez przerwanie GPIO (ESP-IDF).
//!
//! Klawiatura taktuje zegar (10–16,7 kHz); dane są ważne przy opadającym
//! zboczu. Ramka ma 11 bitów: start, 8 bitów danych, parzystość, stop.
//! Przerwa dłuższa niż 1 ms zaczyna nową ramkę (gubi przerwane ramki).
//!
//! Nadawanie do klawiatury ([`send`]): host przytrzymuje zegar w stanie
//! niskim ≥100 µs, wystawia bit startu i puszcza zegar; klawiatura sama
//! taktuje 8 bitów danych, parzystość i stop, a na końcu potwierdza ramkę.
//! Przerwanie przy każdym opadającym zboczu wystawia kolejny bit.
//! Klawiatury dwutrybowe (USB/PS2 przez przejściówkę) często milczą, dopóki
//! nie dostaną polecenia RESET (`send(0xFF)`).
//!
//! Wywołaj [`start`] z wątku na rdzeniu 0: sterownik VGA zajmuje rdzeń 1
//! i jego przerwanie mogłoby opóźnić odczyt bitu.

use crate::queue::ByteQueue;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, AtomicPtr, AtomicU32, Ordering};
use pc_keyboard::Ps2Decoder;

mod ffi {
    use core::ffi::c_void;

    /// Wejście + wyjście z otwartym drenem (linia PS/2 jest „wired-AND”).
    pub const GPIO_MODE_INPUT_OUTPUT_OD: u32 = 7;
    pub const GPIO_PULLUP_ONLY: u32 = 0;
    pub const GPIO_INTR_NEGEDGE: u32 = 2;
    pub const ESP_INTR_FLAG_LEVEL1: i32 = 1 << 1;
    /// `ESP_ERR_INVALID_STATE`: usługa przerwań GPIO już zainstalowana.
    pub const ESP_ERR_INVALID_STATE: i32 = 0x103;

    extern "C" {
        pub fn gpio_reset_pin(gpio: i32) -> i32;
        pub fn gpio_set_direction(gpio: i32, mode: u32) -> i32;
        pub fn gpio_set_pull_mode(gpio: i32, pull: u32) -> i32;
        pub fn gpio_set_intr_type(gpio: i32, intr_type: u32) -> i32;
        pub fn gpio_install_isr_service(flags: i32) -> i32;
        pub fn gpio_isr_handler_add(
            gpio: i32,
            handler: Option<unsafe extern "C" fn(*mut c_void)>,
            arg: *mut c_void,
        ) -> i32;
        pub fn gpio_intr_enable(gpio: i32) -> i32;
        pub fn gpio_intr_disable(gpio: i32) -> i32;
        pub fn gpio_set_level(gpio: i32, level: u32) -> i32;
        pub fn ets_delay_us(us: u32);
        pub fn gpio_get_level(gpio: i32) -> i32;
        pub fn esp_timer_get_time() -> i64;
    }
}

/// Pojemność kolejki bajtów od klawiatury.
pub const QUEUE_SIZE: usize = 64;

/// Bajty odebrane od klawiatury.
pub static QUEUE: ByteQueue<QUEUE_SIZE> = ByteQueue::new();

const FRAME_TIMEOUT_US: i64 = 1000;

/// Odbiór (normalny stan).
const IDLE: i32 = -1;
/// Nadawanie zakończone potwierdzeniem klawiatury.
const SENT_ACK: i32 = 100;
/// Nadawanie zakończone bez potwierdzenia.
const SENT_NACK: i32 = 101;

/// Stan przerwania.
struct IsrState {
    clk_pin: i32,
    data_pin: i32,
    /// Tylko przerwanie: dekoder odbioru i czas ostatniego zbocza.
    inner: UnsafeCell<(Ps2Decoder, i64)>,
    /// Nadawanie: numer następnego zbocza (0–10), [`IDLE`] albo wynik.
    send_step: AtomicI32,
    /// Nadawane bity: 8 bitów danych + parzystość.
    send_bits: AtomicU32,
}

/// Liczniki diagnostyczne: zbocza zegara, odebrane bajty, błędne ramki.
static EDGES: AtomicU32 = AtomicU32::new(0);
static BYTES: AtomicU32 = AtomicU32::new(0);
static FRAME_ERRORS: AtomicU32 = AtomicU32::new(0);

/// Liczniki od startu: (zbocza zegara, odebrane bajty, błędne ramki).
pub fn stats() -> (u32, u32, u32) {
    (
        EDGES.load(Ordering::Relaxed),
        BYTES.load(Ordering::Relaxed),
        FRAME_ERRORS.load(Ordering::Relaxed),
    )
}

/// Stan linii (zegar, dane): w spoczynku obie powinny być w stanie wysokim.
pub fn line_levels() -> Option<(bool, bool)> {
    let ptr = STATE.load(Ordering::Acquire);
    if ptr.is_null() {
        return None;
    }
    // SAFETY: stan żyje do końca programu.
    let st = unsafe { &*ptr };
    unsafe {
        Some((
            ffi::gpio_get_level(st.clk_pin) != 0,
            ffi::gpio_get_level(st.data_pin) != 0,
        ))
    }
}

/// Stan sterownika dla [`send`] (ustawiany raz w [`start`]).
static STATE: AtomicPtr<IsrState> = AtomicPtr::new(core::ptr::null_mut());

#[derive(Debug, PartialEq, Eq)]
pub struct Error(pub i32);

/// Zaczyna odbierać bajty z klawiatury do [`QUEUE`].
///
/// # Safety
/// Wolno wywołać raz dla danego portu. Piny przechodzą pod kontrolę sterownika.
pub unsafe fn start(clk_pin: u8, data_pin: u8) -> Result<&'static ByteQueue<QUEUE_SIZE>, Error> {
    let (clk, data) = (clk_pin as i32, data_pin as i32);
    for pin in [clk, data] {
        check(ffi::gpio_reset_pin(pin))?;
        check(ffi::gpio_set_direction(pin, ffi::GPIO_MODE_INPUT_OUTPUT_OD))?;
        check(ffi::gpio_set_pull_mode(pin, ffi::GPIO_PULLUP_ONLY))?;
        // Linia zwolniona (stan wysoki z podciągnięcia).
        check(ffi::gpio_set_level(pin, 1))?;
    }
    check(ffi::gpio_set_intr_type(clk, ffi::GPIO_INTR_NEGEDGE))?;
    match ffi::gpio_install_isr_service(ffi::ESP_INTR_FLAG_LEVEL1) {
        0 | ffi::ESP_ERR_INVALID_STATE => {}
        e => return Err(Error(e)),
    }
    let state: &'static IsrState = alloc_state(IsrState {
        clk_pin: clk,
        data_pin: data,
        inner: UnsafeCell::new((Ps2Decoder::new(), 0)),
        send_step: AtomicI32::new(IDLE),
        send_bits: AtomicU32::new(0),
    });
    STATE.store(state as *const IsrState as *mut IsrState, Ordering::Release);
    check(ffi::gpio_isr_handler_add(
        clk,
        Some(isr),
        state as *const IsrState as *mut c_void,
    ))?;
    check(ffi::gpio_intr_enable(clk))?;
    Ok(&QUEUE)
}

/// Wynik nadawania bajtu do klawiatury.
#[derive(Debug, PartialEq, Eq)]
pub enum SendError {
    /// Sterownik nie został uruchomiony.
    NotStarted,
    /// Klawiatura nie taktowała zegara (brak klawiatury?).
    Timeout,
    /// Klawiatura nie potwierdziła ramki.
    NoAck,
}

/// Wysyła bajt polecenia do klawiatury i czeka (do ~25 ms) na koniec ramki.
/// Odpowiedź klawiatury (np. 0xFA) trafia do zwykłej kolejki odbioru.
///
/// Blokuje wywołujący wątek, nie wołać z przerwania.
pub fn send(byte: u8) -> Result<(), SendError> {
    let ptr = STATE.load(Ordering::Acquire);
    if ptr.is_null() {
        return Err(SendError::NotStarted);
    }
    // SAFETY: stan żyje do końca programu (alloc_state).
    let st = unsafe { &*ptr };
    // Nieparzysta parzystość: bit 8 = 1, gdy liczba jedynek jest parzysta.
    let parity = (byte.count_ones() % 2 == 0) as u32;
    st.send_bits
        .store(byte as u32 | parity << 8, Ordering::Relaxed);
    unsafe {
        ffi::gpio_intr_disable(st.clk_pin);
        // Żądanie nadawania: zegar w dół na 120 µs, potem bit startu (data = 0).
        ffi::gpio_set_level(st.clk_pin, 0);
        ffi::ets_delay_us(120);
        ffi::gpio_set_level(st.data_pin, 0);
        st.send_step.store(0, Ordering::Release);
        ffi::gpio_set_level(st.clk_pin, 1);
        ffi::gpio_intr_enable(st.clk_pin);
    }
    // 11 taktów po ok. 60–100 µs; z zapasem na wolne klawiatury.
    let mut result = Err(SendError::Timeout);
    for _ in 0..250 {
        match st.send_step.load(Ordering::Acquire) {
            SENT_ACK => {
                result = Ok(());
                break;
            }
            SENT_NACK => {
                result = Err(SendError::NoAck);
                break;
            }
            _ => unsafe { ffi::ets_delay_us(100) },
        }
    }
    // Powrót do odbioru (także po przekroczeniu czasu).
    unsafe {
        ffi::gpio_set_level(st.data_pin, 1);
        ffi::gpio_set_level(st.clk_pin, 1);
    }
    st.send_step.store(IDLE, Ordering::Release);
    result
}

/// Ustawia lampki klawiatury (polecenie 0xED + maska).
pub fn set_leds(scroll: bool, num: bool, caps: bool) -> Result<(), SendError> {
    send(0xED)?;
    // Klawiatura musi odpowiedzieć 0xFA, zanim przyjmie następny bajt.
    unsafe { ffi::ets_delay_us(2000) };
    send(scroll as u8 | (num as u8) << 1 | (caps as u8) << 2)
}

fn check(err: i32) -> Result<(), Error> {
    if err == 0 {
        Ok(())
    } else {
        Err(Error(err))
    }
}

/// Stan przerwania żyje do końca programu. Bez `alloc` wystarcza jedno
/// statyczne miejsce, bo terminal ma jeden port klawiatury.
fn alloc_state(state: IsrState) -> &'static IsrState {
    struct Slot(UnsafeCell<Option<IsrState>>);
    // SAFETY: zapisywany raz w `start`, zanim przerwanie zostanie włączone.
    unsafe impl Sync for Slot {}
    static SLOT: Slot = Slot(UnsafeCell::new(None));
    unsafe {
        *SLOT.0.get() = Some(state);
        (*SLOT.0.get()).as_ref().unwrap_unchecked()
    }
}

unsafe extern "C" fn isr(arg: *mut c_void) {
    let st = &*(arg as *const IsrState);
    // SAFETY: tylko to przerwanie używa `inner`.
    let (decoder, last_us) = &mut *st.inner.get();
    EDGES.fetch_add(1, Ordering::Relaxed);

    let step = st.send_step.load(Ordering::Acquire);
    if (0..=10).contains(&step) {
        // Zbocze zapamiętane przy włączaniu przerwania (nasze własne
        // ściągnięcie zegara) przychodzi przy zegarze już zwolnionym: pomiń.
        if ffi::gpio_get_level(st.clk_pin) != 0 {
            return;
        }
        // Nadawanie: przy zegarze w stanie niskim wystaw kolejny bit;
        // klawiatura czyta go przy zboczu narastającym.
        match step {
            0..=8 => {
                let bit = (st.send_bits.load(Ordering::Relaxed) >> step) & 1;
                ffi::gpio_set_level(st.data_pin, bit);
            }
            // Bit stopu: zwolnij linię danych.
            9 => {
                ffi::gpio_set_level(st.data_pin, 1);
            }
            // Potwierdzenie: klawiatura ściąga dane w dół.
            _ => {
                let ack = ffi::gpio_get_level(st.data_pin) == 0;
                decoder.clear();
                *last_us = ffi::esp_timer_get_time();
                st.send_step
                    .store(if ack { SENT_ACK } else { SENT_NACK }, Ordering::Release);
                return;
            }
        }
        st.send_step.store(step + 1, Ordering::Release);
        return;
    }

    let now = ffi::esp_timer_get_time();
    if now - *last_us > FRAME_TIMEOUT_US {
        decoder.clear();
    }
    *last_us = now;
    let bit = ffi::gpio_get_level(st.data_pin) != 0;
    match decoder.add_bit(bit) {
        Ok(Some(byte)) => {
            BYTES.fetch_add(1, Ordering::Relaxed);
            QUEUE.push(byte);
        }
        Ok(None) => {}
        Err(_) => {
            FRAME_ERRORS.fetch_add(1, Ordering::Relaxed);
            decoder.clear()
        }
    }
}
