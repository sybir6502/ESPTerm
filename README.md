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
ESPTerm/
├── crates/
│   ├── term-core/   emulator VT100/xterm, no_std + alloc, testowany na PC
│   ├── session/     model sesji, walidacja, zapis TOML na karcie SD
│   ├── vga/         sterownik VGA w trybie tekstowym (I2S + DMA) i font 8×16
│   ├── ps2/         klawiatura PS/2: odbiór ramek, układy PL/US/DE
│   └── ui/          ekrany terminala: menu wyboru sesji
├── firmware/        aplikacja dla ESP32 (esp-idf-svc, toolchain Xtensa)
├── examples/sdcard/ przykładowa zawartość karty SD
├── hardware/obudowa/ obudowa do druku 3D (OpenSCAD + STL)
└── scripts/         generatory tabel (strony kodowe)
```

Kod niezależny od sprzętu leży w `crates/` i jest testowany na zwykłym PC.
Firmware tylko łączy go ze sprzętem.

## Testy (na PC)

```bash
cargo test
```

Kod sprzętowy (rejestry I2S, przerwania) da się na PC tylko sprawdzić
kompilatorem:

```bash
cargo check -p vga -p ps2 --features vga/hw,ps2/hw
```

Podgląd ekranu renderowany tą samą funkcją, której używa przerwanie VGA:

```bash
cargo run -p vga --example preview -- podglad.ppm
```

![Podgląd ekranu](docs/podglad-ekranu.png)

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

## Menu sesji

![Menu wyboru sesji](docs/menu.png)

Po włączeniu terminal pokazuje listę sesji z karty SD i wbudowaną sesję
UART 115200 8N1. Sterowanie: strzałki i Enter, cyfry 1–9 od razu uruchamiają
sesję. **F12** w trakcie sesji wraca do menu. Jeśli sesja zakończy się
błędem, menu pokazuje jego opis. Sesja wskazana w `autostart` uruchamia się
po 5 s, chyba że wciśniesz dowolny klawisz.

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

Sesja Bluetooth ma dwa tryby (`role`):

- `client`: terminal łączy się z urządzeniem o adresie `address`, np. z modułem
  HC-05 wbudowanym w urządzenie; `pin` to PIN parowania (domyślnie `1234`);
- `server`: terminal jest widoczny jako port szeregowy o nazwie `device_name`
  i czeka, aż połączy się z nim telefon albo komputer.

Pole `autostart` w `config.toml` (nazwa pliku sesji bez `.toml`) wybiera
sesję uruchamianą automatycznie po 5 s od włączenia.
Hasła SSH nie są zapisywane: albo klucz z katalogu `keys/`, albo hasło
wpisywane przy połączeniu.

## Stan i plan

| Etap | Zakres | Stan |
|---|---|---|
| 0 | Emulator VT100/xterm, UTF-8 i strony kodowe, kodowanie klawiszy, format sesji, zapis na SD | ✅ gotowe i przetestowane na PC |
| 0 | Szkielet firmware: montowanie SD, wybór sesji, UART, pętla sesji | ⚠️ napisane, jeszcze nie skompilowane |
| 1 | Sterownik VGA (I2S + DMA, 640×480, tryb tekstowy 80×30) i font 8×16 z polskimi znakami | ⚠️ logika przetestowana na PC, część sprzętowa czeka na test na płytce |
| 1 | Klawiatura PS/2 z układami PL (programisty), US, DE | ⚠️ jw. |
| 2 | Menu wyboru sesji | ⚠️ napisane, czeka na test na płytce |
| 2 | Edycja sesji i ustawień w menu | ⏳ |
| 3 | Wi-Fi, telnet, SSH (`sunset`) | ⏳ |
| 4 | Bluetooth SPP: klient (np. HC-05) i serwer (telefon, PC) | ⚠️ napisane, czeka na test na płytce |

Konsola USB (`espflash monitor`) działa równolegle z klawiaturą PS/2: wpisane
w niej znaki też idą na łącze. Gdy sterownik VGA się nie uruchomi, zmienione
wiersze ekranu są wypisywane w konsoli.

Skróty lokalne: **Shift+PgUp / Shift+PgDn** przewijają historię.

## Jak działa obraz

Nie ma bufora ramki (640×480 bajtów nie zmieściłoby się w szybkim RAM).
DMA wysyła przez I2S1 kolejne linie z pierścienia 16 linii, a przerwanie co
8 linii rysuje następne 8 z bufora znaków 80×30. Zegar pikseli 25,175 MHz
pochodzi z APLL. Bajt piksela to RGB222 + HSYNC + VSYNC, tak jak w FabGL dla
tej płytki. Przerwanie działa na rdzeniu 1, a Wi-Fi, Bluetooth i klawiatura
na rdzeniu 0.

Pamięć wewnętrzna: około 10 KB na bufor znaków, 10 KB na pierścień linii
i 12 KB na deskryptory DMA. Font (714 znaków) zajmuje 11 KB flasha.

## Licencje

Kod: MIT (plik `LICENSE`). Font „ESPTerm 8x16” w `crates/vga` to wycinek
[Terminus Font](https://terminus-font.sourceforge.net/) (Copyright © 2020
Dimitar Toshkov Zhekov) na licencji SIL Open Font License 1.1
(`crates/vga/font/OFL.txt`). Generator: `scripts/gen_font.py`.

## Uwagi sprzętowe

- Piny są w `firmware/src/board.rs`. Zewnętrzny port szeregowy to gniazdo
  PS/2 myszy (mysz nie jest używana). Linie przechodzą przez konwertery
  poziomów płytki, więc w gnieździe jest UART TTL 5 V:

  | Pin mini-DIN 6 | Sygnał PS/2 | UART | GPIO |
  |---|---|---|---|
  | 1 | DATA | RX (wejście terminala) | 27 |
  | 5 | CLK | TX (wyjście terminala) | 26 |
  | 3 | GND | masa | – |
  | 4 | +5 V | zasilanie przejściówki | – |

  Do RS-232 wystarczy przejściówka z MAX232 zasilanym z pinu 4; do urządzeń
  TTL 3,3 V trzeba dzielnika lub konwertera na linii TX. Wyjście TX to otwarty
  dren z podciągnięciem 22 kΩ, więc powyżej 115200 Bd dodaj w przejściówce
  podciągnięcie ok. 4,7 kΩ do 5 V.
- Bluetooth Classic i Wi-Fi na raz zajmują dużo wewnętrznego RAM, dlatego
  w danej chwili działa tylko jedno radio, zależnie od rodzaju sesji.
