//! Odbiór z klawiatury PS/2 przez przerwanie GPIO (ESP-IDF).
//!
//! Klawiatura taktuje zegar (10–16,7 kHz); dane są ważne przy opadającym
//! zboczu. Ramka ma 11 bitów: start, 8 bitów danych, parzystość, stop.
//! Przerwa dłuższa niż 1 ms zaczyna nową ramkę (gubi przerwane ramki).
//!
//! Na razie tylko odbiór: terminal nie wysyła komend do klawiatury
//! (np. zapalania lampek Caps/Num Lock).
//!
//! Wywołaj [`start`] z wątku na rdzeniu 0: sterownik VGA zajmuje rdzeń 1
//! i jego przerwanie mogłoby opóźnić odczyt bitu.

use crate::queue::ByteQueue;
use core::cell::UnsafeCell;
use core::ffi::c_void;
use pc_keyboard::Ps2Decoder;

mod ffi {
    use core::ffi::c_void;

    pub const GPIO_MODE_INPUT: u32 = 1;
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
        pub fn gpio_get_level(gpio: i32) -> i32;
        pub fn esp_timer_get_time() -> i64;
    }
}

/// Pojemność kolejki bajtów od klawiatury.
pub const QUEUE_SIZE: usize = 64;

/// Bajty odebrane od klawiatury.
pub static QUEUE: ByteQueue<QUEUE_SIZE> = ByteQueue::new();

const FRAME_TIMEOUT_US: i64 = 1000;

/// Stan używany wyłącznie przez przerwanie.
struct IsrState {
    data_pin: i32,
    inner: UnsafeCell<(Ps2Decoder, i64)>,
}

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
        check(ffi::gpio_set_direction(pin, ffi::GPIO_MODE_INPUT))?;
        check(ffi::gpio_set_pull_mode(pin, ffi::GPIO_PULLUP_ONLY))?;
    }
    check(ffi::gpio_set_intr_type(clk, ffi::GPIO_INTR_NEGEDGE))?;
    match ffi::gpio_install_isr_service(ffi::ESP_INTR_FLAG_LEVEL1) {
        0 | ffi::ESP_ERR_INVALID_STATE => {}
        e => return Err(Error(e)),
    }
    let state: &'static IsrState = alloc_state(IsrState {
        data_pin: data,
        inner: UnsafeCell::new((Ps2Decoder::new(), 0)),
    });
    check(ffi::gpio_isr_handler_add(
        clk,
        Some(isr),
        state as *const IsrState as *mut c_void,
    ))?;
    check(ffi::gpio_intr_enable(clk))?;
    Ok(&QUEUE)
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
    let now = ffi::esp_timer_get_time();
    if now - *last_us > FRAME_TIMEOUT_US {
        decoder.clear();
    }
    *last_us = now;
    let bit = ffi::gpio_get_level(st.data_pin) != 0;
    match decoder.add_bit(bit) {
        Ok(Some(byte)) => {
            QUEUE.push(byte);
        }
        Ok(None) => {}
        Err(_) => decoder.clear(),
    }
}
