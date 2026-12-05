//! Przypisanie pinów płytki TTGO VGA32 v1.4 (ESP32-WROVER).
//!
//! Wartości VGA, PS/2, SD i audio pochodzą z dokumentacji FabGL dla tej płytki.
//! Sprawdź je na schemacie swojego egzemplarza (są klony z innym rozkładem).

#![allow(dead_code)]

// VGA: 2 bity na kanał (64 kolory) i synchronizacja. Kolory jako [LSB, MSB].
pub const VGA_RED: [u8; 2] = [21, 22];
pub const VGA_GREEN: [u8; 2] = [18, 19];
pub const VGA_BLUE: [u8; 2] = [4, 5];
pub const VGA_HSYNC: u8 = 23;
pub const VGA_VSYNC: u8 = 15;

pub const VGA_PINS: vga::hw::Pins = vga::hw::Pins {
    red: VGA_RED,
    green: VGA_GREEN,
    blue: VGA_BLUE,
    hsync: VGA_HSYNC,
    vsync: VGA_VSYNC,
};

// PS/2: port 0 (klawiatura) i port 1 (mysz).
pub const PS2_KBD_CLK: u8 = 33;
pub const PS2_KBD_DATA: u8 = 32;
pub const PS2_MOUSE_CLK: u8 = 26;
pub const PS2_MOUSE_DATA: u8 = 27;

// Karta microSD przez SPI (SPI3/VSPI).
pub const SD_MISO: u8 = 2;
pub const SD_MOSI: u8 = 12; // pin strappingowy: karta nie może go podciągać przy starcie
pub const SD_CLK: u8 = 14;
pub const SD_CS: u8 = 13;

pub const AUDIO_OUT: u8 = 25;

// UART0 jest podłączony do konwertera USB (CH340) i służy jako konsola/log.
pub const CONSOLE_TX: u8 = 1;
pub const CONSOLE_RX: u8 = 3;

// Zewnętrzny port szeregowy (UART2) dla sesji „serial”: gniazdo PS/2 myszy.
//
// Mysz nie jest używana, a obie linie jej portu przechodzą na płytce przez
// tranzystorowe konwertery poziomów z podciągnięciem 22 kΩ do 5 V. W gnieździe
// jest więc UART TTL 5 V (wyjście typu otwarty dren, stan spoczynkowy wysoki):
//
//   mini-DIN 6: 1 = DATA = RX (GPIO27), 5 = CLK = TX (GPIO26), 3 = GND, 4 = +5 V
//
// Na RS-232 potrzebny jest konwerter poziomów (np. MAX232 zasilany z pinu 4).
// Zbocza narastające ciągnie tylko 22 kΩ, więc powyżej 115200 Bd warto dodać
// w przejściówce podciągnięcie ok. 4,7 kΩ do 5 V na linii TX.
pub const SERIAL_RX: u8 = PS2_MOUSE_DATA;
pub const SERIAL_TX: u8 = PS2_MOUSE_CLK;
