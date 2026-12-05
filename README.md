# VGA32 Term

Smart terminal na płytce **TTGO VGA32 v1.4** (ESP32‑WROVER z 4 MB PSRAM, wyjście VGA,
PS/2, microSD), napisany w Rust.

Docelowe funkcje:

- ASCII, UTF‑8 i 8‑bitowe strony kodowe (CP437, CP852, ISO‑8859‑1/2)
- port szeregowy z dowolną prędkością i formatem ramki
- port szeregowy przez Bluetooth (SPP)
- Wi‑Fi, telnet i SSH
- menu konfiguracyjne w stylu curses
- predefiniowane sesje zapisane na karcie SD

## Struktura

```text
vga32-term/
├── crates/
│   ├── term-core/   emulator VT100/xterm, no_std + alloc, testowany na PC
│   └── session/     model sesji, walidacja, zapis TOML na karcie SD
├── firmware/        aplikacja dla ESP32 (esp-idf-svc, toolchain Xtensa)
├── examples/sdcard/ przykładowa zawartość karty SD
└── scripts/         generatory tabel (strony kodowe)
```

Kod niezależny od sprzętu leży w `crates/` i jest testowany na zwykłym PC.
Firmware tylko łączy go ze sprzętem.

## Testy (na PC)

```bash
cargo test
```

## Budowanie firmware

Jednorazowo trzeba zainstalować toolchain Rust dla Xtensa i narzędzia:

```bash
cargo install espup ldproxy espflash
```

```bash
espup install
```

```bash
. ~/export-esp.sh
```

Budowanie i wgrywanie (pierwszy build pobiera ESP-IDF, co trwa kilkanaście minut):

```bash
cd firmware && cargo run --release
```

## Karta SD

Skopiuj katalog `examples/sdcard/vga32term` do katalogu głównego karty (FAT32).
Każda sesja to osobny plik w `sessions/`:

```toml
name = "Router Cisco (konsola)"

[terminal]                    # wszystkie pola opcjonalne
encoding = "utf8"             # albo { legacy = "cp852" } / "iso-8859-2" / "cp437" / "ascii"
term_type = "xterm"
local_echo = false
implicit_cr = false           # odebrany LF działa jak CR+LF
enter = "cr"                  # cr | cr-lf | lf
backspace = "del"             # del | bs
scrollback = 1000

[transport]
kind = "serial"               # serial | bluetooth | telnet | ssh
baud = 9600
data_bits = 8
parity = "none"               # none | even | odd
stop_bits = "1"               # "1" | "1.5" | "2"
flow = "none"                 # none | rts-cts | xon-xoff
```

Pozostałe przykłady (SSH, Bluetooth, starsze kodowania) są w `examples/sdcard`.
Hasła SSH nie są zapisywane: albo klucz z katalogu `keys/`, albo hasło
wpisywane przy połączeniu.

## Stan i plan

| Etap | Zakres | Stan |
|---|---|---|
| 0 | Emulator VT100/xterm, UTF-8 i strony kodowe, kodowanie klawiszy, format sesji, zapis na SD | ✅ gotowe i przetestowane na PC |
| 0 | Szkielet firmware: montowanie SD, wybór sesji, UART, pętla sesji | ⚠️ napisane, jeszcze nie skompilowane |
| 1 | Sterownik VGA (I2S + DMA, 640×480, tryb tekstowy 80×30) i font 8×16 z polskimi znakami | ⏳ następny |
| 1 | Klawiatura PS/2 z układem PL | ⏳ |
| 2 | Menu konfiguracyjne (ratatui) i edycja sesji | ⏳ |
| 3 | Wi-Fi, telnet, SSH (`sunset`) | ⏳ |
| 4 | Bluetooth SPP | ⏳ |

Do czasu powstania sterowników VGA i PS/2 firmware używa konsoli USB
(`espflash monitor`): wpisane znaki idą na łącze, a zmienione wiersze ekranu
są wypisywane w konsoli.

## Uwagi sprzętowe

- Piny są w `firmware/src/board.rs`. Zewnętrzny UART ma RX=GPIO34
  i TX=GPIO26 (linia zegara portu myszy PS/2), bo GPIO2 z przykładów FabGL
  jest też linią karty SD. **Sprawdź to na schemacie przed podłączeniem.**
- Do RS-232 potrzebny jest konwerter poziomów (np. MAX3232). Płytka ma
  logikę 3,3 V.
- Bluetooth Classic i Wi-Fi na raz zajmują dużo wewnętrznego RAM, dlatego
  w danej chwili działa tylko jedno radio, zależnie od rodzaju sesji.
